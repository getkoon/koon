# Agent events — what koon consumes and what it records

koon learns about the work from the agents' own files and from hook events. This page
lists the events it consumes today and the Work Graph records each one produces
(`work-graph.md`). An agent or tool that emits the same events gets the same memory.

Hooks never block the agent: a failure is logged locally and the agent goes on.

| Event (Claude Code hook) | Input koon reads                      | Record produced |
| ------------------------ | ------------------------------------- | --------------- |
| `session-start`          | session id, working directory         | the resume card of the current task, returned to the agent (≤ 400 tokens) |
| `user-prompt-submit`     | session id                            | clears the session's waiting state |
| `post-tool-use`          | tool name, command, exit status       | a passing test command becomes **observed** evidence on the code state; any tool use clears the waiting state |
| `notification`           | notification type, message            | an **attention** record: the session waits for the person (`permission`, `question`, `idle`) |
| `permission-request`     | session id, tool                      | an attention record with reason `permission` |
| `pre-compact`            | —                                     | an instruction to keep decisions, dead ends and the next step |
| `stop`                   | session id, transcript path           | an **automatic checkpoint** (commit, diff stat, files written, commands, errors); a claim of "tests pass" without proof becomes **declared** evidence, never verified; once per code change, a request to record decisions |

## MCP tools

Agents that speak MCP write and read the memory directly (`koon mcp`, stdio):

| Tool            | Effect                                                         |
| --------------- | -------------------------------------------------------------- |
| `koon_remember` | records a note (`decision`, `dead_end`, `finding`, `next`, `note`), source `declared`, actor the agent |
| `koon_resume`   | returns the resume card of a task or branch                    |
| `koon_evidence` | records declared evidence; only evidence koon ran is `verified` |

## Files read

Sessions of Claude Code, Codex, OpenCode and Cursor are read from the agents' own files,
never written to. What each file holds is in `docs/agent-data.md`.
