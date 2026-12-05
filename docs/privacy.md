# Privacy

koon is local-first. This page lists everything that can leave the machine; anything not
listed here does not.

## What stays local

- The memory, the Work Graph, the session index and the settings:
  `~/.local/share/koon` and `~/.config/koon/config.toml` (or `KOON_DATA_DIR`).
- Agent transcripts are **read** where the agents wrote them, never copied elsewhere,
  never written to.
- Nothing is written in your repositories, except a file you approve by name.
- No telemetry, no analytics, no crash reporting.

## Every network call

| When | To | What is sent | Started by |
|---|---|---|---|
| `koon tracker sync`, `connect`, `filter` | Linear API (`api.linear.app`) | the query for issues assigned to you, your API key | you |
| same | your Jira Cloud site | the same query, your e-mail and API token | you |
| `koon tracker sync` | GitHub, through `gh` | the pull request listing (`gh pr list`), with `gh`'s own login | you |
| `koon cloud` | Codex Cloud, through `codex cloud list` | what the `codex` CLI sends, with its own login | you |
| `koon mcp-servers --probe <name>` | the MCP server you name | an MCP `initialize` request, no credential | you |
| an approved remote write (library, via an interface) | Linear, Jira or GitHub | exactly the change shown and approved | you |

Conversations, notes and code are never sent anywhere by koon. A **Context Passport**
(`koon passport export`) is a local file; carrying it is up to you.

## Private sessions

A session marked private is kept out of the search index, the memory, every resume
card, every handoff and every export.

## Tokens

Tracker tokens are read hidden or from stdin, stored in the system keychain (macOS
Keychain, Secret Service on Linux), never written to disk, logs or command lines, and
redacted from any message koon prints or logs.
