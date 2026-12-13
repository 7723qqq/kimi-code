Create, append to, or replace a file entirely.

- Use Write only for new files, complete replacements, or content with little continuity.
- Do not create unsolicited documentation files (`*.md` write-ups, `README`s, summaries) unless asked or required (e.g. the plan-mode plan file, a mandated changeset).
- Read before overwriting an existing file.
- Write ignores the Read/Edit line-number view. NEVER include line prefixes.
- Write outputs content literally, including supplied line endings: \n stays LF, \r\n stays CRLF.
- For a new file too large for one call, write the first chunk, then append only each new chunk. Append adds no newline. Use Edit for targeted changes to existing files.
