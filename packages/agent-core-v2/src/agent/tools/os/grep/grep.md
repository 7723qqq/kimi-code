Search file contents using regular expressions (powered by ripgrep). Grep locates content and file paths; it is not a substitute for reading a file. Use Read on the matched file and surrounding region before editing or drawing conclusions.

Use Grep to find unknown content or file locations; use Read directly when inspecting a known file's contents. After locating a definition, use Read (and LSP when available) to understand the full implementation, callers, and related tests.

Write patterns in ripgrep regex syntax, which differs from POSIX `grep` syntax. For example, braces are special, so escape them as `\{` to match a literal `{`.

Hidden files are searched by default. Use `path` to narrow the search. The default returns paths; set `output_mode=content` for matching lines. For truncated output, keep the search arguments and use the reported offset.
