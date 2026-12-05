---
name: resume
description: Show where the current task was left — next step, decisions, dead ends, evidence — from the local work memory. Use when the user asks where they were, what was decided, or before resuming a task.
argument-hint: "[T-3]"
allowed-tools: Bash(koon resume:*)
---

Run `work resume $ARGUMENTS` in the repository and show the card as it is.

- Treat "Don't redo" lines as approaches that already failed: do not try them again unless the user asks.
- A "stale" evidence line means the code changed since those tests ran: run them again before relying on them.
- If the card is only a title, say there is no memory yet and offer to record decisions with the `koon_remember` tool.
