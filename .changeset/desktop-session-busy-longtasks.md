---
"@moonshot-ai/kimi-code": patch
---

Wire the desktop session busy long-task watcher into the renderer: a composable watches the active session's busy state (main turn active, in-flight or queued prompts) and starts/stops the PerformanceObserver long-task sampler at busy-window boundaries, reporting session_busy_longtasks samples. Adds direct tests for the file-capture service cache semantics.
