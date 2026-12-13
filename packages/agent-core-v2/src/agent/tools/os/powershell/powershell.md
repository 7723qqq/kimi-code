Run a non-interactive PowerShell script directly on Windows (PowerShell 7 when available, otherwise Windows PowerShell 5.1). Use this for cmdlets, Windows APIs and .NET rather than nesting PowerShell in Bash. Use Bash for POSIX commands, git and project build tools.

Each call starts a fresh process without a profile. Pass ordinary script text, not an encoded command. Use `cwd` to set the working directory. Combined UTF-8 stdout and stderr may be truncated. Non-zero exits, timeouts and interruptions are reported separately.

Foreground timeout: ${DEFAULT_TIMEOUT_S}s by default, maximum ${MAX_TIMEOUT_S}s. ${TIMEOUT_GUIDANCE}

${BACKGROUND_GUIDANCE}
