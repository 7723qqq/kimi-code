---
"kimi-code-app": patch
"@moonshot-ai/app-client": patch
"@moonshot-ai/app-i18n": patch
---

Navigate back and forward between sessions (#5395). The desktop app adds Back/Forward shortcuts (Cmd+[ and Cmd+] on macOS, Alt+Left and Alt+Right on Windows and Linux), mouse side-button history navigation, and top-left history buttons behind the session mentions lab flag; the shortcut settings only list them in the desktop app. Session history entries keep their draft project, entry and key so going back to a new-chat page restores what was last shown, a deleted session entry is replaced by the most recent session, and a session that cannot load right now keeps the user where they are with a warning. Skill activation now claims the session before resolving referenced sessions.
