# The six UX rules

These rules are a contract. Every change — a command, an output line, an interface — is
held to them in review. A change must improve at least one rule and degrade none.

| Rule | Non-negotiable | In practice |
|---|---|---|
| **Effortless** | Never ask for something koon already knows. | The workspace, branch, task and agent are found, not typed. `koon` alone is useful. |
| **Aware** | The state of the work can always be understood. | One command says where the work stands; every listing has `--json`; a failure says what failed, why, and what to do. |
| **Remembering** | Never lose useful context. | Decisions, dead ends and checkpoints are kept; a replaced fact is dated, never deleted; forgetting is explicit. |
| **Predictable** | An action has foreseeable consequences. | Reads never write; a remote write is shown in full and approved first; nothing runs behind the person's back. |
| **Quiet** | Only signal what deserves attention. | Successes stay quiet; one line per finding; no colour or symbol without meaning; ASCII when asked. |
| **Muscle Memory** | A command or a shortcut keeps its meaning. | A command, flag or key is never repurposed; a rename keeps the old name working through a deprecation. |

## Writing for koon

- Plain words over jargon. Say what happened, then what to do.
- Every fact says where it comes from. When a source does not say, write *unknown*.
- Times are relative when recent (`2h ago`), absolute otherwise.
- No exclamation marks, no emoji in output.
