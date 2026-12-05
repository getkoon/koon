# Context Passport — format 1

A passport carries one task's knowledge to another machine or another tool: the task,
its plan, and the notes still in force (superseded notes are left out). It is a single
JSON document, schema `schemas/passport-v1.schema.json`.

```json
{
  "koon_passport": 1,
  "from": "atlas-laptop",
  "exported_at": 1764864000,
  "task": { "key": "T-3", "title": "Authentication", "description": null, "status": "in_progress" },
  "plan": [ { "text": "Short-lived access tokens", "done": true } ],
  "notes": [
    { "kind": "decision", "source": "declared", "text": "Rotate refresh tokens.", "actor": "agent:claude", "at": 1764860000 }
  ]
}
```

| Field            | Rule                                                                 |
| ---------------- | -------------------------------------------------------------------- |
| `koon_passport`  | MUST be `1`. A reader MUST refuse any other value.                   |
| `from`           | the machine (or tool) that made it                                   |
| `exported_at`    | Unix seconds                                                         |
| `task.status`    | `todo`, `in_progress` or `done`                                      |
| `notes[].kind`   | `decision`, `dead_end`, `finding`, `next`, `note` (`work-graph.md` §3) |
| `notes[].source` | `observed`, `declared`, `verified` — kept as is on import            |

On import, a reader creates a new task and marks every note as imported: its origin
names the passport and the machine it came from, and its original date is kept. A
passport never contains a private session, a token or a transcript.
