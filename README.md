<p align="center">
  <img src="assets/brand/koon-icon-dark.svg" width="96" alt="koon">
</p>

<h1 align="center">koon.</h1>

<p align="center">
  <strong>Never lose your work.</strong><br>
  The open-source memory and continuity layer for agentic development.
</p>

<p align="center">
  Local-first · Agent-agnostic · Open source · Written in Rust
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#six-promises">What it does</a> ·
  <a href="docs/commands.md">Commands</a> ·
  <a href="#build-on-koon">Build on koon</a> ·
  <a href="spec/work-graph.md">Work Graph spec</a>
</p>

> *Koon* comes from the Breton *koun*: memory. The mark is a standing stone that is also a
> cursor — what stays, and what waits for you.

---

## Why koon

You run three agents in three projects. One is waiting for a permission, one finished ten
minutes ago, one is lost in a terminal you closed. Yesterday's decision lives in a
conversation you will never find again.

Your agents forget. Your work shouldn't. koon keeps the work around the agents — the
sessions on disk, the tasks they serve, the decisions and dead ends, the proof that tests
passed on which commit — and hands it to the next session, whatever the agent: Claude
Code, Codex, OpenCode and Cursor today.

## Six promises

| | | |
|---|---|---|
| **Memory** | *Never forget.* | Decisions, dead ends, findings and the next step, per task, from you or from the agents (MCP). The **resume card** gives the next session where things stand in under 400 tokens. `koon remember` · `resume` · `memory` · `search` |
| **Continuity** | *Never start over.* | Every session found, resumed in its own folder, handed over to another agent with its last exchanges; a checkpoint after each agent turn; a task carried to another machine. `koon session` · `claude` · `codex` · `opencode` · `fork` · `passport` |
| **Context** | *Everything connected.* | The **Work Graph**: tasks, sessions, commits, evidence, pull requests and tracker issues, linked with their source and how sure koon is. Linear, Jira and Backlog.md, read-only. `koon task` · `tracker` · `graph` |
| **Evidence** | *Trust what is done.* | Checks run by koon recorded on the exact code state; acceptance criteria tied to what proves them; stale proof is never shown as current. `koon verify` · `checks` · `criteria` · `evidence` · `health` |
| **Awareness** | *Know what matters.* | Which agent is waiting for you, which one is going in circles, which two write the same file; what changed since you left. `koon` · `agents` · `brief` · `status` |
| **Intelligence** | *Work smarter.* | Tokens per session, task and project; how long your loops take; a task replayed step by step, with where a passing check started failing. `koon usage` · `stats` · `replay` |

Every command is in the [command reference](docs/commands.md).

## Install

**Requirements:** macOS or Linux, Git. To build from source: Rust 1.89 or later
([rustup.rs](https://rustup.rs)).

### From source

```sh
git clone https://github.com/getkoon/koon && cd koon
cargo install --locked --path crates/koon-cli   # puts `koon` in ~/.cargo/bin
koon --version
```

### Prebuilt binaries

Each tagged release on the [Releases page](https://github.com/getkoon/koon/releases) has a
binary for macOS (Apple silicon, Intel) and Linux (x86_64, arm64), with its checksum and
build provenance:

```sh
tar xzf koon-v*-aarch64-apple-darwin.tar.gz
shasum -a 256 -c koon-v*-aarch64-apple-darwin.tar.gz.sha256
mv koon-v*-aarch64-apple-darwin/koon /usr/local/bin/
```

A Homebrew formula is on the [roadmap](ROADMAP.md).

### First steps

```sh
koon doctor     # storage, Git, agents and tracker tokens: what is ready
koon            # the interface: Home, Inbox, Tasks, Agents, Memory (or `koon ui`)
koon status     # the same picture as plain text, for scripts and pipes
```

Nothing to configure for local use. The five-minute tour is in
[Getting started](docs/getting-started.md).

### Claude Code plugin (optional)

The resume card at start, waiting states, checkpoints after each turn, the MCP memory
tools and the status line. From the cloned repository:

```sh
claude plugin marketplace add "$PWD/plugins"
claude plugin install koon@koon-local --scope user
koon init       # adds the status line, asks first, keeps yours
```

### Uninstall

```sh
cargo uninstall koon-cli          # or delete the binary you copied
rm -rf ~/.local/share/koon ~/.config/koon   # koon's data and settings
```

## Build on koon

koon is an engine before it is a command. Interfaces are replaceable; the knowledge stays.

```
 Experiences    koon-cli · koon-tui · your editor · your agent
 koon API       Rust SDK (koon) · JSON (--json on listings) · MCP (koon mcp)
 koon Engine    Memory · Continuity · Context · Evidence · Awareness · Intelligence
                Work Graph, stored in SQLite: one database per workspace
 Adapters       Claude Code · Codex · OpenCode · Cursor · GitHub · Linear · Jira · Backlog.md
```

```rust
let ctx = koon::context::Context::open(std::path::Path::new("."))?;
println!("{}", ctx.resume_card(&ctx.default_scope()?)?);
```

| Crate | Role |
|---|---|
| [`koon`](crates/koon) | the SDK: open a workspace, load what koon knows, launch agents, the Claude Code integration; re-exports the two below |
| [`koon-engine`](crates/koon-engine) | the model of the work: store, memory, Work Graph, evidence, Git state |
| [`koon-adapters`](crates/koon-adapters) | what koon reads from the world: agents and their sessions, trackers, GitHub |
| [`koon-cli`](crates/koon-cli) | the `koon` command |
| [`koon-tui`](crates/koon-tui) | the terminal interface, built on the SDK |

The data model is an open specification, independent of this implementation:
[Work Graph](spec/work-graph.md), [Context Passport](spec/passport.md),
[agent events](spec/events.md). Runnable examples are in [`examples/`](examples).

## Principles

- **Local-first.** Everything stays in `~/.local/share/koon`; nothing is written in your
  repositories; nothing leaves the machine unless you ask. See [privacy](docs/privacy.md).
- **Honest.** Every fact says where it comes from and how sure koon is. When a source does
  not say, koon says *unknown*.
- **Quiet.** koon speaks when something deserves attention, not before.

Every change is held to six UX rules: [docs/ux-principles.md](docs/ux-principles.md).

## Quality

| | Target | Held by |
|---|---|---|
| Test suite | under 60 s, on every pull request | `make verify`, CI on macOS and Linux |
| CLI start | under 100 ms on an ordinary project | `make bench` |
| Indexed search | under 100 ms | `make bench` |
| Code | no `unsafe`, no `unwrap`, no `panic!` | workspace lints, denied |
| Storage | migrations tested, an unreadable database recovered | store tests |
| Commands | every one documented | the reference is generated and checked by a test |

## Contributing

Contributions are welcome: read [CONTRIBUTING.md](CONTRIBUTING.md), the
[roadmap](ROADMAP.md) and the [governance](GOVERNANCE.md). Security issues go through
[SECURITY.md](SECURITY.md), never a public issue.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you explicitly state otherwise, any
contribution intentionally submitted for inclusion in koon by you, as defined in the
Apache-2.0 license, shall be dual licensed as above, without any additional terms or
conditions.
