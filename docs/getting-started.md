# Getting started

Five minutes, from nothing to an agent that remembers.

## 1. Install

```sh
git clone https://github.com/getkoon/koon && cd koon
cargo install --locked --path crates/koon-cli
koon doctor            # storage, Git, agents: what is ready
```

## 2. See where the work stands

In any project:

```sh
koon                   # the interface: last session, tasks, changes
koon status            # the same, as plain text
koon session list --everywhere     # every agent session on this machine
koon search "refresh token"        # every conversation and decision, by words
```

## 3. Start an agent with its context

```sh
koon task new "Authentication"
koon claude            # or codex, opencode: the resume card goes with it
```

## 4. Keep what matters

From you, or from the agent through MCP (`koon mcp`):

```sh
koon remember --kind decision "Short-lived access tokens, rotating refresh tokens"
koon remember --kind dead-end "Tokens in localStorage: readable by any script"
koon remember --kind next "Invalidate refresh tokens on logout"
koon resume            # what the next session will be told
```

## 5. Prove it is done

```sh
koon checks add "Unit tests" "cargo test"
koon verify            # runs the checks, records the result on this exact code
koon health            # one line: is the proof current?
```

## 6. Connect Claude Code (optional)

```sh
claude plugin marketplace add "$PWD/plugins"
claude plugin install koon@koon-local --scope user
koon init
```

Every new Claude Code session now starts with its resume card, every finished turn leaves
a checkpoint, and the agent records decisions itself.

## 7. Connect your tracker (optional)

```sh
koon tracker connect jira --site acme.atlassian.net --email you@acme.com
koon tracker sync
```

Next: the [command reference](commands.md), the [architecture](architecture.md), the
[Work Graph specification](../spec/work-graph.md).
