---
name: attach
description: Attach the current Claude Code session (and the notes taken on this branch) to a task of the Koon memory. Use when the user says this session belongs to a task, like T-3.
argument-hint: "T-3"
allowed-tools: Bash(koon task:*), Bash(koon session list:*)
---

1. Run `work session list --json` and find the session whose `native_ref` is the current Claude session id; if it is not listed, take the most recent one and say so.
2. Run `work task attach <S-id> $ARGUMENTS`.
3. Report the line `koon` printed. If the task does not exist, run `work task list` and ask which one.
