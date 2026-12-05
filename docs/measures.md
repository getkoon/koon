# What koon measures

What the agent files say is in `docs/agent-data.md`. This page gives the thresholds,
methods and measurements behind each claim koon makes about live agents, usage, replay
and the Work Graph. Nothing is estimated: when a source does not say, koon says *unknown*.

## Live agents (`koon agents`)

- **Live**: a Claude Code session with a process file in `~/.claude/sessions`; a Codex
  session whose transcript was written in the last 10 minutes (Codex keeps no process
  file). State: Claude's own `status`; Codex's last `task_started` / `task_complete`;
  OpenCode's newest message (a finished answer that is not `tool-calls` ends the turn).
- **Facts** (files written, commands run, errors) come from the end of the transcript
  (the last 2 MB) and are labelled `(transcript)`. Private sessions are never read.
- **Going in circles** (`watch::stuck`): the same call (tool and target) 4 times among
  the last 12 calls with at least 2 errors in that stretch; or 4 errors among the last
  8 steps. Running the tests often while they pass is not a loop.
- **Conflicts**: a file written by two live sessions, compared relative to each
  session's folder (two worktrees of one repository writing `src/a.rs` conflict at
  merge time). Both sessions and their folders are named.
- koon only reports: it sends no key to an agent and stops or merges nothing.

`koon agents --support` prints what each agent exposes and what it does not.

## FinOps (`koon usage`)

Tokens are added as each agent counts them; a session whose transcript holds no counts is
listed as **unknown** and left out of every total. Cost is shown only where the agent
writes it (OpenCode). No price table is kept in koon: a guessed price would be a lie the
day prices change.

## Cloud sessions

- **Codex Cloud**: `codex cloud list --json` returns `{tasks, cursor}`; `codex cloud
  status|diff|apply <id>` read and apply a task. koon calls the `codex` CLI, which keeps
  its own credentials: no token is read, copied or sent by koon.
- **Claude Code**: `claude --cloud [description|id|url]` creates or attaches a cloud
  session, `claude --teleport [id]` brings one to this machine. There is no listing
  command: koon offers to attach by id or URL, read-only otherwise.
- **Cursor**: no CLI on this machine, so no cloud listing.

## Work Graph suggestions (`koon graph suggest`)

A commit is suggested to implement a task when its subject shares **at least two
distinctive words** with the task's title (words of four letters or more, a word found in
more than three task titles is not distinctive) **and those words cover at least half of
the title's words**. A tie between two tasks suggests nothing. Suggestions are `inferred`
links with their reason; `koon graph accept <n>` makes one `declared`,
`koon graph reject <n>` dates it out and records it so it is never suggested again.

Precision measured on koon's own repository (2026-12-04, the last 200 commits, the 108
tasks of its backlog), each suggestion judged by hand against the commit:

| Rule | Suggestions | Right | Precision |
|---|---|---|---|
| two distinctive words | 23 | 17 | 74 % |
| + cover half the title (kept) | 15 | 15 | 100 % |

The six wrong ones shared generic words of long titles (`pull request`, `handoff task`,
`claude codex`); the coverage rule removed them and three right ones.

## Work Replay (`koon replay T-3`)

A task's steps in order — sessions, checkpoints, notes, verified checks — each with the
command that opens its object as it was then (`git checkout <sha>`, `git show --stat`).
A check that passed and then failed is a regression: the last passing commit and the
first failing one bound the suspects (`git log good..bad`).

Demonstrated on koon's own history (2026-12-04): with a `cargo fmt --check` check,
`koon verify` passed at `c9db6bd`, failed at `6aba573`, passed again at `8f28486`.
`koon replay` named the regression `c9db6bd..6aba573` and its two suspects; the culprit,
`6aba573` (an unformatted test), was one of them.

## Session Fork (`koon fork <id> [--worktree]`)

Verified on real Claude Code sessions (2026-12-04, `claude -p … --model haiku`): a session
asked to remember a word, then `claude --resume A --fork-session --session-id B` answered
with that word while A's transcript kept its 42 lines (the parent is never written to).
The same fork run from a Git worktree of the repository also answered, its transcript
filed under the worktree's folder. `--worktree` therefore creates the worktree
(`../<repo>-fork-<title>`, branch `koon/fork-<title>`) and starts the fork in it, in one
step. Codex, OpenCode and Cursor have no fork flag: koon says so.
