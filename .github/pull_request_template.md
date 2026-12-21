<!--
Thank you for your contribution to Kimi Code!
External PRs are accepted for approved bug fixes only: link an issue that a maintainer has approved (an `/approve` comment). External feature PRs are not accepted.
外部 PR 仅接受获批准的 bug 修复：请链接维护者已批准（`/approve` 评论）的 issue；不接受外部 feature PR。

See [CONTRIBUTING.md](../CONTRIBUTING.md) for more.
-->

<!-- If the UI changes, start with a "Screenshots / Recordings" section here, above "Requirement or Bug",
     with before/after images. -->

## Requirement or Bug

<!-- If there's an issue, write Resolve #(issue_number) and add one sentence of context.
     Otherwise, in 2–3 plain sentences: who hits what problem, and what this PR makes possible. -->

## Bug Reproduction Steps

<!-- Required for bug PRs only; write N/A for feature PRs.
     Prefer writing in the issue and linking here; if no issue exists, write directly. -->

## Root Cause

<!-- Required for bug PRs only. Explain the root cause.
     State whether this is a fundamental fix or a workaround. -->

## Tests

<!-- Required for bug and feature PRs. Pick each layer with "测试放哪层" in tests/AGENTS.md.
     One row per test or guard; for a bug, the primary guard first.
     | Role (primary guard, extra guard, acceptance, variant) | Rule row (for example S3, L1, A1) | Where (test file and title, rule, or checklist entry) | Evidence |
     Evidence for a bug guard: the command you ran with the fix reverted and the failing lines,
     or why no runnable proof exists. Evidence for a feature test: the command you ran and its result. -->

## Code Changes

<!-- Help the reviewer understand the change without reading the diff.
     For changes that span modules, introduce new concepts, or replace an old path, start with the
     core idea and a diagram of the resulting structure, then the key decisions and where to start reading.
     Pair diagrams and tables with sentences that explain why. -->

## Scope and Module Evidence

<!-- Required for ports, migrations, path replacements, or work that discovers a missing dependency.
     Start with the agreed scope (issue, spec, or exact upstream revision) and follow
     CONVENTIONS.md → Scope and module completeness. One row per obligation:
     | Original obligation | Live owner and production wiring / consumers | Verification | Status / approval |
     Name unimplemented or unverified obligations. For a deviation, link its exact approval;
     neither a previous exception nor an allowlist entry counts. Otherwise write N/A with the reason. -->

## Behavior Changes and Affected Users

<!-- List every observable behavior this PR changes, one row each, including behavior you
     consider "unchanged" whose branch conditions moved, and prompt-text edits sentence by sentence.
     | Behavior | Before | After | Who relies on the old behavior | Escape hatch |
     Name affected users concretely (client, provider dialect, platform, config state, data written
     by older versions, external scripts); see .agents/skills/review-pr/surfaces.md.
     Write "None" with evidence if nothing observable changes.
     Then list affected modules and the test coverage for each row. -->

## User-Facing Text (i18n)

<!-- Answer all three for any change that adds or edits text a user reads:
     1. Which class is it (CONVENTIONS.md → i18n Conventions)? C1 UI copy (needs t()),
        C2 model asset (English by design), C3 protocol/decision data (stable id, never
        a rendered label), C4 developer diagnostic (log/throw text).
     2. For C1: are the keys added to BOTH en and zh in this PR, and is any
        errorCodes.* entry backed by a code in the engine registry?
     3. Does anything compare message text (`=== 'Some sentence'`)? If yes, stop:
        export a constant from the producing package and compare that instead
        (tools/review → text-as-protocol). -->

## How This Was Verified

<!-- List the commands you actually ran and what each reported (exit code, passed and failed counts).
     For each check you did not run, write "Not verified" and why; never report an existing failure as a pass.
     If the change touches paths, subprocesses, shells or terminal input, name the platforms you
     checked and how. -->

## Checklist

- [ ] I have read the [CONTRIBUTING](../CONTRIBUTING.md) document.
- [ ] I have linked a related issue (external PRs: issue must have a maintainer's `/approve`).
- [ ] I have added tests that prove my feature works.
- [ ] The behavior-change table above is complete, and every removed behavior or flipped default is named in the changeset and either has an escape hatch or was explicitly approved by a maintainer in this PR.
- [ ] Ran `gen-changesets` skill, or this PR needs no changeset.
- [ ] Ran `gen-docs` skill, or this PR needs no doc update.
