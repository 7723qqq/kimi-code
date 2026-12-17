Execute a `${SHELL_NAME}` command. Use this for shell semantics — pipes, env, and anything the dedicated tools do not cover.

- File paths → `Glob`. Use `ls` for directory entries, including empty directories.
- File contents → `Grep` to locate matches or `Read` to inspect a known file. Use `Read` on matched files before editing; never patch from search output.
- File edits → `Edit`/`Write`. Do not use `grep`, `cat`, `sed`, or shell redirection for file work.
- Communicate directly, not through `echo` or `printf`.

Each call runs in a fresh shell: variables and `cd` do not persist, so pass `cwd` or use absolute paths. stdout and stderr are combined and may be truncated; a non-zero exit ends the output with `Command failed with exit code: N`. Do not run interactive commands or commands that never exit. ${TIMEOUT_GUIDANCE}

${BACKGROUND_GUIDANCE}

- Use `&&` for commands that depend on each other. Issue independent read-only commands (separate `git show`, `ls`, or status checks) as parallel Bash calls in one response instead of chaining them or stitching their output with `echo` separators.
- Do not use superuser privileges unless explicitly instructed. Run `git commit`, `git push`, `git reset`, or `git rebase` only with explicit user authorization for that operation. A commit request does not authorize a push.
- Command availability depends on the host; run `which <command>` before relying on an uncommon one. For GitHub work (PRs, issues, CI runs, API queries), prefer the `gh` CLI when installed.
