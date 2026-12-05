# The koon Work Graph — specification

Status: **draft 0.1**, describing what koon 0.1 stores. Independent of the Rust
implementation: any tool may produce or consume data in this model.

The key words MUST, SHOULD and MAY are to be read as in RFC 2119.

## 1. Purpose

Agentic work is scattered: a task lives in a tracker, the work in agent sessions, the
result in commits and pull requests, the proof in test runs, the reasons in
conversations. The Work Graph connects them **without owning them**. It records the
*relations* between things of the work, each with where it came from, how sure it is,
and since when it holds.

## 2. Entities

An entity is a thing of the work, identified in its own source. The graph never copies
the thing; it refers to it.

| Kind           | Identifier                                   | Source of truth            |
| -------------- | -------------------------------------------- | -------------------------- |
| `task`         | local task id (`3`, shown `T-3`)             | koon, or a mirrored tracker |
| `issue`        | `provider:key` (`linear:ORB-142`)            | Linear, Jira, Backlog.md   |
| `session`      | the agent's own session id                   | the agent's files          |
| `commit`       | full SHA                                     | Git                        |
| `branch`       | branch name                                  | Git                        |
| `pull_request` | `owner/repo#number`                          | the forge                  |
| `evidence`     | local evidence id                            | koon (§4)                  |
| `note`         | local note id                                | koon (§3)                  |

## 3. Knowledge: notes

A **note** is a piece of knowledge about the work. Its kind says what it is:

| Kind       | Meaning                                         |
| ---------- | ----------------------------------------------- |
| `decision` | something decided, and why                      |
| `dead_end` | something tried that does not work — don't redo |
| `finding`  | something learned                               |
| `next`     | the next step                                   |
| `note`     | anything else worth keeping                     |

A note has a **scope** (a task, or a branch, or the project), a **source** (§6), an
**actor** (`person`, `agent:claude`, `hook`…), a **time**, and MAY have an **origin**:
the message it was captured from (session, file, excerpt).

A note is never edited. A newer note MAY **supersede** it: the old one gets
`superseded_at` and stays in history. Forgetting a note (`koon forget`) is the only
deletion, and is the person's right.

## 4. Proof: evidence and checkpoints

**Evidence** is the result of a check (tests, build, lint, CI) tied to the exact state
of the code it ran on: the commit SHA **and** a fingerprint of the uncommitted changes.
Evidence on another code state is *stale*: it MUST NOT be presented as current proof.

| Field          | Meaning                                              |
| -------------- | ---------------------------------------------------- |
| `label`        | what ran (`cargo test`)                              |
| `passed`       | the outcome                                          |
| `commit_sha`   | the commit checked out                               |
| `fingerprint`  | hash of the uncommitted changes, if any              |
| `source`       | `verified` (koon ran it), `observed`, `declared`     |
| `counts`       | tests passed / run, when the output says             |
| `exit_code`, `duration_ms`, `output` (tail) | as observed             |

A **checkpoint** is what one finished agent turn left: the commit checked out, the diff
stat of the working tree, the files written, the number of commands and errors.

## 5. Relations

A **link** relates two entities.

| Relation     | From → To                       | Meaning                         |
| ------------ | ------------------------------- | ------------------------------- |
| `worked_on`  | session → task                  | a session worked on a task      |
| `implements` | commit, branch → task           | the code implements the task    |
| `verifies`   | evidence → commit               | a check ran on that commit      |
| `contains`   | pull_request → commit           | the pull request contains it    |
| `decided_in` | note → session                  | a note was decided in a session |
| `about`      | note, evidence → task           | it is about that task           |
| `on_branch`  | session, evidence → branch      | it happened on that branch      |
| `blocks`     | issue → issue                   | the tracker says one blocks the other |

## 6. Qualifiers — what makes a link trustworthy

Every link MUST carry these qualifiers. They are what distinguishes the Work Graph from
a list of associations.

| Qualifier   | Field                       | Meaning                                         |
| ----------- | --------------------------- | ----------------------------------------------- |
| Provenance  | `source`                    | what produced it: `hook`, `branch name`, `gh`, `person`, `agent:claude`… |
| Confidence  | `confidence`                | how sure: see below                             |
| Timestamp   | `valid_from`                | since when it holds (Unix seconds)              |
| Validity    | `replaced_at`               | when something newer took its place; empty while current |
| Actor       | in `source`                 | who produced it (`person`, `agent:<name>`, `hook`) |
| Evidence    | a `verifies` link           | what allows checking it                         |
| Reason      | `reason` (optional)         | why, in words, for inferred links               |

**Confidence** is ordered:

1. `inferred` — guessed (similar words, a score). A **suggestion**: it MUST NOT be shown
   or used as a fact until a person accepts it (it then becomes `declared`). A rejected
   suggestion MUST NOT be suggested again.
2. `declared` — said by a person or an agent.
3. `observed` — seen directly (a hook fired, a branch name, the forge's API).
4. `verified` — checked against the thing itself (tests ran on that commit).

Only `observed` and `verified` links are facts.

## 7. History

The graph is append-only in spirit:

- At most one **current** link exists for a given (from, relation, to).
- Recording the same link with another confidence **replaces** it: the old link gets
  `replaced_at`, the new one starts at its `valid_from`. Nothing is deleted.
- A reader MAY ask what was true at any past time `t`: links with
  `valid_from ≤ t < replaced_at` (or no `replaced_at`).

## 8. Privacy

- A session marked private MUST be kept out of every index, card, export and link.
- Nothing in the graph leaves the machine unless the person asks (§ export, `passport.md`).

## 9. Interchange

- `passport.md` — one task's knowledge, carried to another machine (JSON, versioned).
- `events.md` — the agent events koon consumes and the records they produce.
- `schemas/` — JSON Schemas for the interchange formats.

## 10. Versioning

This specification is versioned independently of koon. A breaking change to an
interchange format increments its own format number (`koon_passport: 1`).
