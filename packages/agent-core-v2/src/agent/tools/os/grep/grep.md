Search file contents using regular expressions (powered by ripgrep).

Use Grep to find unknown content or file locations; use Read directly when inspecting a known file's contents.

Write patterns in ripgrep regex syntax, which differs from POSIX `grep` syntax. For example, braces are special, so escape them as `\{` to match a literal `{`.

Hidden files are searched by default. Use `path` to narrow the search. The default returns paths; set `output_mode=content` for matching lines. For truncated output, keep the search arguments and use the reported offset.
