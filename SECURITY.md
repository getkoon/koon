# Security policy

koon reads agent transcripts, Git repositories and tracker tokens. A flaw there matters,
and we treat reports seriously.

## Reporting a vulnerability

**Do not open a public issue.** Use GitHub's private vulnerability reporting
(*Security → Report a vulnerability* on the repository). Include what you found, how to
reproduce it, the version (`koon --version`) and the platform.

You will get an acknowledgement within **3 working days** and an assessment within
**10 working days**. Fixes are released as soon as they are ready; you are credited in
the changelog unless you prefer otherwise. Please give us **90 days** before disclosing.

## Supported versions

Before 1.0, only the latest release receives security fixes.

## What koon promises

- Nothing leaves the machine unless the person asks: no telemetry, no implicit upload of
  conversations ([docs/privacy.md](docs/privacy.md) lists every network call).
- Tracker tokens live in the system keychain, are never written to disk, logs or
  command lines, and are redacted from error messages.
- Sessions marked private are kept out of the index, the memory, every card and export.
- No remote write without the person's explicit approval of the exact change.
- No `unsafe` code (`unsafe_code = "forbid"` on every crate).

A report that breaks one of these promises is in scope.
