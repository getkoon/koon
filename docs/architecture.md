# Architecture

koon is a Cargo workspace of five crates. Dependencies only point down: an interface
depends on the SDK, the SDK on the adapters and the engine, the adapters on the engine.
Rust, SQLite (rusqlite), Clap, Ratatui for the interface; no async runtime.

```
crates/
├─ koon-cli/        the `koon` command: one module per command group, --json on listings
├─ koon-tui/        `koon` (or `koon ui`): Home, Inbox, Tasks, Agents, Memory, Activity and the command bar
│   ├─ model        what each view shows, computed from Data (pure, tested)
│   ├─ bar          the smart bar: > actions # tasks @ projects / sessions ! memory ? ask
│   ├─ app          state and keys; an effect for the caller (launch, switch, create)
│   └─ ui           drawing with Ratatui; NO_COLOR honoured; restored on every exit
├─ koon/            the SDK — what an interface builds on
│   ├─ context      a workspace opened once: settings, store, registry, tracker sync
│   ├─ app          what koon knows without a screen (Data, load), launching an agent
│   │               (prepare, run_agent), continuity between agents, the context banner
│   ├─ claude/      the Claude Code integration: hooks, MCP server, status line, init
│   └─ brief, adr_plan
├─ koon-adapters/   what koon reads from the world
│   ├─ agents       Claude Code, Codex, OpenCode, Cursor: launch, resume, fork plans
│   ├─ history/     every agent session on disk, live state, full-text index
│   ├─ activity/    what a session did, read from its transcript (tokens, files, commands)
│   ├─ watch        live agents: loops, conflicts, waiting
│   ├─ trackers/    Linear, Jira (read, cached, keychain) · backlog: Backlog.md
│   ├─ delivery/    pull requests, CI and reviews through gh · remote/: approved writes
│   ├─ capabilities/ env/   what each agent reads; how the project boots
│   └─ settings, recipes, stats, adapter
└─ koon-engine/     the model of the work — no network, no agent
    ├─ store/       one SQLite database per workspace + registry; migrations; recovery
    ├─ memory       the resume card: next, decided, dead ends, evidence; ≤ 400 tokens
    ├─ graph        Work Graph queries over typed, dated, qualified links
    ├─ verify/ checks/ acceptance   checks run on an exact code state, criteria
    ├─ git          status, diff, code state (commit + fingerprint), read-only
    ├─ passport replay suggest pulls  interchange, history, inferred links, PR model
    └─ paths time fit quote errlog …  the small things everything uses
```

`koon` re-exports `koon-engine` and `koon-adapters`, so `koon::store` or
`koon::history` work from any crate built on it. The data model is specified
independently in `spec/`.

## Storage

- `~/.local/share/koon/workspaces/<fnv1a(path)>.sqlite` — tasks, plans, sessions, issues,
  notes, evidence, links, checkpoints. Nothing is written in the repository.
- `~/.local/share/koon/registry.sqlite` — known workspaces, session marks, bookmarks.
- `PRAGMA user_version` migrations. An unreadable file is renamed `*.corrupt-<time>` and
  replaced.

## Launching an agent

`app::run_agent` prints the context banner, spawns the agent with inherited stdio in the
workspace root, records the session (`running`, pid), waits, then records the exit code
and the agent's own id.

Agents (verified with `--help`): Claude `--session-id <uuid>` chosen by koon, resume
`--resume <id>`; Codex id read from `~/.codex/sessions/**/rollout-*.jsonl`, resume
`codex resume <id>`; OpenCode id from `opencode session list --format json`, resume
`opencode -s <id>`. Otherwise the id stays unknown and no resume is offered.

## Rules

No async runtime: launching is blocking by nature, Git reads take milliseconds, tracker sync runs
in a thread. Lints deny `unwrap`, `expect`, `panic!` and `unsafe`. Nothing in koon
approves a remote write on the person's behalf (`remote::approve` is for an interface,
once the person confirmed).

## Work memory

`notes` (kind, source, supersedes, branch, actor, origin) and `evidence` (commit SHA +
fingerprint of uncommitted changes). The resume card reaches the next session: Claude
through `--append-system-prompt`, Codex and OpenCode at the start of the first prompt,
Claude Code sessions started directly through the plugin's SessionStart hook. The Stop hook
records an Automatic Checkpoint per finished turn and asks once to record decisions when
the code changed and nothing was remembered.

**Attention.** Table `attention`: one row per session waiting for the person, with a
reason (`permission`, `question`, `idle`), the agent's message and the time. Set by the
`Notification` hook (payload captured on a real session: `docs/agent-data.md`) and by
`PermissionRequest`; cleared by `UserPromptSubmit`, any `PostToolUse` and `Stop`.

## Tests

`make test` runs the whole suite within 60 s (compilation excluded).
