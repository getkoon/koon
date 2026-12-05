# Command reference

Generated from `koon --help`; do not edit by hand (`UPDATE_DOCS=1 cargo test -p koon-cli`).

## `koon status`

```text
Last session, tasks and Git changes of this workspace

Usage: koon status [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --json
          Machine-readable output (JSON)

  -h, --help
          Print help
```

## `koon session`

```text
Start, list and resume agent sessions

Usage: koon session [OPTIONS] <COMMAND>

Commands:
  new      Launch an agent here; returns when it exits
  list     The sessions of this workspace, newest first
  resume   Resume a session by its id, like S-6
  handoff  Hand a session's last exchanges (Claude Code, Codex or Cursor) to another agent
  help     Print this message or the help of the given subcommand(s)

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon session new`

```text
Launch an agent here; returns when it exits

Usage: koon session new [OPTIONS]

Options:
      --agent <AGENT>
          claude, codex or opencode (default: the first installed)

      --dir <DIR>
          Workspace directory (default: the current directory)

      --task <TASK>
          Task to work on, like T-3

      --prompt <PROMPT>
          First prompt, passed to the agent

  -h, --help
          Print help
```

### `koon session list`

```text
The sessions of this workspace, newest first

Usage: koon session list [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --json
          Machine-readable output (JSON)

      --all
          Include archived sessions

      --everywhere
          Every Claude Code and Codex session on this machine, all projects

  -h, --help
          Print help
```

### `koon session resume`

```text
Resume a session by its id, like S-6

Usage: koon session resume [OPTIONS] <SESSION>

Arguments:
  <SESSION>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon session handoff`

```text
Hand a session's last exchanges (Claude Code, Codex or Cursor) to another agent

Usage: koon session handoff [OPTIONS] --to <TO> <SESSION>

Arguments:
  <SESSION>
          The agent's session id, or its first characters

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --to <TO>
          claude, codex, opencode or cursor

      --print
          Print the text instead of launching the agent

  -h, --help
          Print help
```

## `koon task`

```text
Local tasks and their optional plan

Usage: koon task [OPTIONS] <COMMAND>

Commands:
  new     Create a local task
  list    Every task, with its plan progress and what blocks it
  show    A task: its plan, blockers, sessions and timeline
  attach  Attach a session to a task (`none` detaches it)
  help    Print this message or the help of the given subcommand(s)

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon task new`

```text
Create a local task

Usage: koon task new [OPTIONS] <TITLE>

Arguments:
  <TITLE>
          

Options:
      --description <DESCRIPTION>
          What the task is about; its first line shows in the banner

      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon task list`

```text
Every task, with its plan progress and what blocks it

Usage: koon task list [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --json
          Machine-readable output (JSON)

  -h, --help
          Print help
```

### `koon task show`

```text
A task: its plan, blockers, sessions and timeline

Usage: koon task show [OPTIONS] <TASK>

Arguments:
  <TASK>
          The task, like T-3

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --json
          Machine-readable output (JSON)

  -h, --help
          Print help
```

### `koon task attach`

```text
Attach a session to a task (`none` detaches it)

Usage: koon task attach [OPTIONS] <SESSION> <TASK>

Arguments:
  <SESSION>
          

  <TASK>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon changes`

```text
Changed files in the working tree (read-only)

Usage: koon changes [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --json
          Machine-readable output (JSON)

  -h, --help
          Print help
```

## `koon workspace`

```text
Known workspaces

Usage: koon workspace [OPTIONS] <COMMAND>

Commands:
  list  Every workspace koon has seen
  help  Print this message or the help of the given subcommand(s)

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon workspace list`

```text
Every workspace koon has seen

Usage: koon workspace list [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon doctor`

```text
Check storage, Git and agents

Usage: koon doctor [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon ui`

```text
The interface (also `koon` alone): Home, Inbox, Tasks, Agents, Memory, Activity and the command bar (> actions, # tasks, @ projects, / sessions, ! memory, ? ask)

Usage: koon ui [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon remember`

```text
Remember a decision, a dead end, a finding or the next step (Koon memory)

Usage: koon remember [OPTIONS] <TEXT>

Arguments:
  <TEXT>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --kind <KIND>
          decision, dead-end, finding, next or note
          
          [default: note]

      --task <TASK>
          Task, like T-3 (default: from the branch name, else the branch itself)

      --project
          Knowledge of the whole project, not of one task

      --replaces <REPLACES>
          Id of a note this one replaces (the old one is kept and dated)

      --actor <ACTOR>
          Who says it: claude, codex, me…

      --source <SOURCE>
          declared (default), observed or verified
          
          [default: declared]

  -h, --help
          Print help
```

## `koon resume`

```text
Print the resume card: where you left off, decisions, dead ends, evidence

Usage: koon resume [OPTIONS] [TASK]

Arguments:
  [TASK]
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --json
          Machine-readable output (JSON)

  -h, --help
          Print help
```

## `koon evidence`

```text
Record evidence (tests, CI…) tied to the exact state of the code

Usage: koon evidence [OPTIONS] <LABEL>

Arguments:
  <LABEL>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --pass
          

      --fail
          

      --task <TASK>
          

  -h, --help
          Print help
```

## `koon memory`

```text
List the memory of a task or branch, with note ids

Usage: koon memory [OPTIONS] [TASK]

Arguments:
  [TASK]
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --json
          Machine-readable output (JSON)

  -h, --help
          Print help
```

## `koon forget`

```text
Forget a note for good (memory must be erasable)

Usage: koon forget [OPTIONS] <NOTE>

Arguments:
  <NOTE>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon confirm`

```text
Confirm a note an agent proposed: it is verified from now on

Usage: koon confirm [OPTIONS] <NOTE>

Arguments:
  <NOTE>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon capabilities`

```text
Skills, commands, subagents and instruction files, and which agent reads each

Usage: koon capabilities [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon permissions`

```text
Permissions in effect and instruction files read, per agent (read only)

Usage: koon permissions [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon mcp-servers`

```text
MCP servers of each agent and what is wrong; `--probe <name>` starts one to check it

Usage: koon mcp-servers [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --probe <PROBE>
          

      --agent <AGENT>
          Which agent's server, when several agents name one the same

  -h, --help
          Print help
```

## `koon env`

```text
How this project boots: its commands and services, read from its files (runs nothing)

Usage: koon env [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon bookmark`

```text
Session Bookmarks: list them, promote one to a note

Usage: koon bookmark [OPTIONS] <COMMAND>

Commands:
  list     Every bookmark, newest first
  promote  Turn a bookmark into a note of this project's memory
  help     Print this message or the help of the given subcommand(s)

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon bookmark list`

```text
Every bookmark, newest first

Usage: koon bookmark list [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon bookmark promote`

```text
Turn a bookmark into a note of this project's memory

Usage: koon bookmark promote [OPTIONS] <BOOKMARK>

Arguments:
  <BOOKMARK>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --kind <KIND>
          decision, dead-end, finding, next or note
          
          [default: note]

      --task <TASK>
          The task it is about, like T-3 (default: the project)

  -h, --help
          Print help
```

## `koon tracker`

```text
Linear and Jira, read-only: connect, filter, sync, and where each stands

Usage: koon tracker [OPTIONS] <COMMAND>

Commands:
  status      Each tracker: connected or not, its filter, its issues and its last sync
  connect     Connect a tracker, read-only. The token is asked for (hidden) or read from stdin
  disconnect  Disconnect a tracker and remove its token from the keychain
  filter      The part of a tracker this workspace looks at: a Linear team or a Jira project
  sync        Fetch the issues of every connected tracker and this repository's pull requests now
  help        Print this message or the help of the given subcommand(s)

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon tracker status`

```text
Each tracker: connected or not, its filter, its issues and its last sync

Usage: koon tracker status [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon tracker connect`

```text
Connect a tracker, read-only. The token is asked for (hidden) or read from stdin

Usage: koon tracker connect [OPTIONS] <COMMAND>

Commands:
  linear  Linear, with a personal API key
  jira    Jira Cloud, with an API token of this account
  help    Print this message or the help of the given subcommand(s)

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

#### `koon tracker connect linear`

```text
Linear, with a personal API key

Usage: koon tracker connect linear [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

#### `koon tracker connect jira`

```text
Jira Cloud, with an API token of this account

Usage: koon tracker connect jira [OPTIONS] --site <SITE> --email <EMAIL>

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --site <SITE>
          The site, like acme.atlassian.net (a pasted page of it works too)

      --email <EMAIL>
          The account's e-mail address

  -h, --help
          Print help
```

### `koon tracker disconnect`

```text
Disconnect a tracker and remove its token from the keychain

Usage: koon tracker disconnect [OPTIONS] <PROVIDER>

Arguments:
  <PROVIDER>
          linear or jira

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon tracker filter`

```text
The part of a tracker this workspace looks at: a Linear team or a Jira project

Usage: koon tracker filter [OPTIONS] <PROVIDER> [VALUE]

Arguments:
  <PROVIDER>
          linear or jira

  [VALUE]
          The team or project key; none looks at everything assigned to you

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon tracker sync`

```text
Fetch the issues of every connected tracker and this repository's pull requests now

Usage: koon tracker sync [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon agents`

```text
What every live agent is doing: files, commands, loops, conflicts

Usage: koon agents [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --json
          Machine-readable output (JSON)

      --support
          What each agent exposes to koon, and what it does not

  -h, --help
          Print help
```

## `koon usage`

```text
Tokens per session, task and project, read from the agents' transcripts

Usage: koon usage [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --json
          Machine-readable output (JSON)

  -h, --help
          Print help
```

## `koon replay`

```text
A task's steps in order, and where a passing check started failing

Usage: koon replay [OPTIONS] <TASK>

Arguments:
  <TASK>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon graph`

```text
Work Graph suggestions: infer, accept, reject

Usage: koon graph [OPTIONS] <COMMAND>

Commands:
  suggest  Infer links (commits to the tasks they implement) and list the open suggestions
  accept   Accept a suggestion: it becomes a declared link
  reject   Reject a suggestion: it is never suggested again
  help     Print this message or the help of the given subcommand(s)

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon graph suggest`

```text
Infer links (commits to the tasks they implement) and list the open suggestions

Usage: koon graph suggest [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon graph accept`

```text
Accept a suggestion: it becomes a declared link

Usage: koon graph accept [OPTIONS] <LINK>

Arguments:
  <LINK>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon graph reject`

```text
Reject a suggestion: it is never suggested again

Usage: koon graph reject [OPTIONS] <LINK>

Arguments:
  <LINK>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon passport`

```text
Carry a task's context to another machine

Usage: koon passport [OPTIONS] <COMMAND>

Commands:
  export  Write a task's plan and notes to a file; says its size first
  import  Create the task here, its notes marked imported
  help    Print this message or the help of the given subcommand(s)

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon passport export`

```text
Write a task's plan and notes to a file; says its size first

Usage: koon passport export [OPTIONS] <TASK>

Arguments:
  <TASK>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -o, --output <OUTPUT>
          Default: T-3.koon-passport.json in the current directory

  -h, --help
          Print help
```

### `koon passport import`

```text
Create the task here, its notes marked imported

Usage: koon passport import [OPTIONS] <FILE>

Arguments:
  <FILE>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon fork`

```text
Fork a Claude Code session: a new one from its history, the parent untouched

Usage: koon fork [OPTIONS] <SESSION>

Arguments:
  <SESSION>
          The agent's session id, or its first characters

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --worktree
          Run the fork in a new Git worktree on its own branch

  -h, --help
          Print help
```

## `koon cloud`

```text
Agent sessions running in the cloud, read-only

Usage: koon cloud [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon stats`

```text
How long your work loops take: medians of the last 30 days, from this machine only

Usage: koon stats [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon search`

```text
Every conversation and every decision, found by words

Usage: koon search [OPTIONS] <WORDS>...

Arguments:
  <WORDS>...
          The words to find (all of them)

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon brief`

```text
What changed since you last worked here, each line with its source

Usage: koon brief [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon health`

```text
One health line from the existing doctors (no new probe runs)

Usage: koon health [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon claude`

```text
Start Claude Code here, recorded as a session

Usage: koon claude [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon codex`

```text
Start Codex here, recorded as a session

Usage: koon codex [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon opencode`

```text
Start OpenCode here, recorded as a session

Usage: koon opencode [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon mcp`

```text
MCP server for agents (stdio): koon_remember, koon_resume, koon_evidence

Usage: koon mcp [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon recipe`

```text
Run a saved launch (~/.config/koon/recipes.toml, .koon/recipes.toml)

Usage: koon recipe [OPTIONS] <NAME>

Arguments:
  <NAME>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon checks`

```text
The checks koon runs to verify work here (build, tests, lint): list, add, remove

Usage: koon checks [OPTIONS] [COMMAND]

Commands:
  add     Add a check, or change the one of the same name
  remove  Remove a check
  help    Print this message or the help of the given subcommand(s)

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon checks add`

```text
Add a check, or change the one of the same name

Usage: koon checks add [OPTIONS] <NAME> <COMMAND>

Arguments:
  <NAME>
          As shown: "Unit tests"

  <COMMAND>
          The shell command, run from the repository root

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --kind <KIND>
          build, test, lint, types or other
          
          [default: test]

  -h, --help
          Print help
```

### `koon checks remove`

```text
Remove a check

Usage: koon checks remove [OPTIONS] <NAME>

Arguments:
  <NAME>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon criteria`

```text
A task's acceptance criteria and what proves each (link to a check, verify by hand)

Usage: koon criteria [OPTIONS] [COMMAND]

Commands:
  link    Prove criterion <n> with a check (its result updates the criterion)
  verify  Record that you verified criterion <n> yourself (who and when are kept)
  help    Print this message or the help of the given subcommand(s)

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --task <TASK>
          The task (T-3, TASK-20, ABC-142); default: the branch's task

  -h, --help
          Print help
```

### `koon criteria link`

```text
Prove criterion <n> with a check (its result updates the criterion)

Usage: koon criteria link [OPTIONS] <NUMBER> <CHECK>

Arguments:
  <NUMBER>
          

  <CHECK>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

### `koon criteria verify`

```text
Record that you verified criterion <n> yourself (who and when are kept)

Usage: koon criteria verify [OPTIONS] <NUMBER>

Arguments:
  <NUMBER>
          

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

  -h, --help
          Print help
```

## `koon verify`

```text
Run the checks (output live) and record each result as verified evidence

Usage: koon verify [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --task <TASK>
          The task (T-3, TASK-20, ABC-142); default: the branch's task

      --all
          Keep going after a failure

  -h, --help
          Print help
```

## `koon statusline`

```text
Status line for Claude Code (JSON on stdin)

Usage: koon statusline [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --then <THEN>
          An existing status line command to keep above ours

  -h, --help
          Print help
```

## `koon init`

```text
Add the status line to Claude Code's settings (asks first) and show how to install the plugin

Usage: koon init [OPTIONS]

Options:
      --dir <DIR>
          Workspace directory (default: the current directory)

      --settings <SETTINGS>
          Settings file (default: ~/.claude/settings.json)

      --yes
          Do not ask

  -h, --help
          Print help
```
