//! Schema migrations, tracked with `PRAGMA user_version`.

use anyhow::Result;
use rusqlite::Connection;

const MIGRATIONS: &[&str] = &[
    // 1 — P0 model. `notes` is kept minimal; P1 adds kind, source and supersedes.
    "CREATE TABLE tasks (
        id INTEGER PRIMARY KEY,
        title TEXT NOT NULL,
        description TEXT,
        status TEXT NOT NULL CHECK (status IN ('todo', 'in_progress', 'done')),
        source TEXT NOT NULL DEFAULT 'local',
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
    );
    CREATE TABLE plan_steps (
        id INTEGER PRIMARY KEY,
        task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
        position INTEGER NOT NULL,
        text TEXT NOT NULL,
        done INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE sessions (
        id INTEGER PRIMARY KEY,
        task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
        agent TEXT NOT NULL,
        title TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        last_seen_at INTEGER NOT NULL,
        pid INTEGER,
        exit_code INTEGER,
        state TEXT NOT NULL CHECK (state IN ('running', 'exited', 'unknown')),
        native_ref TEXT,
        archived INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE external_refs (
        id INTEGER PRIMARY KEY,
        task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
        provider TEXT NOT NULL,
        key TEXT NOT NULL,
        title TEXT NOT NULL,
        status TEXT NOT NULL,
        status_category TEXT NOT NULL CHECK (status_category IN ('todo', 'in_progress', 'done')),
        priority TEXT,
        url TEXT,
        updated_at TEXT,
        fetched_at INTEGER NOT NULL,
        UNIQUE (provider, key)
    );
    CREATE TABLE notes (
        id INTEGER PRIMARY KEY,
        task_id INTEGER REFERENCES tasks(id) ON DELETE CASCADE,
        session_id INTEGER REFERENCES sessions(id) ON DELETE SET NULL,
        text TEXT NOT NULL,
        at INTEGER NOT NULL
    );
    CREATE TABLE sync_state (
        provider TEXT PRIMARY KEY,
        last_attempt_at INTEGER,
        last_ok_at INTEGER,
        last_error TEXT
    );",
    // 2 — P1 work memory: typed notes with their source, replaced notes kept and dated,
    // and evidence tied to the exact state of the code.
    "ALTER TABLE notes ADD COLUMN kind TEXT NOT NULL DEFAULT 'note'
        CHECK (kind IN ('decision', 'dead_end', 'finding', 'next', 'note'));
    ALTER TABLE notes ADD COLUMN source TEXT NOT NULL DEFAULT 'declared'
        CHECK (source IN ('observed', 'declared', 'verified'));
    ALTER TABLE notes ADD COLUMN supersedes INTEGER REFERENCES notes(id);
    ALTER TABLE notes ADD COLUMN superseded_at INTEGER;
    ALTER TABLE notes ADD COLUMN branch TEXT;
    ALTER TABLE notes ADD COLUMN actor TEXT;
    CREATE TABLE evidence (
        id INTEGER PRIMARY KEY,
        task_id INTEGER REFERENCES tasks(id) ON DELETE CASCADE,
        branch TEXT,
        label TEXT NOT NULL,
        passed INTEGER NOT NULL,
        commit_sha TEXT,
        fingerprint TEXT,
        at INTEGER NOT NULL
    );",
    // 3 — sessions started directly in Claude Code (hooks): the code state at start,
    // and whether the Stop hook already asked once to record decisions.
    "ALTER TABLE sessions ADD COLUMN start_fingerprint TEXT;
    ALTER TABLE sessions ADD COLUMN nudged INTEGER NOT NULL DEFAULT 0;",
    // 4 — Attention Queue: why a session waits for the person (Claude Code's
    // Notification and PermissionRequest hooks); one row per waiting session.
    "CREATE TABLE attention (
        session_id INTEGER PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
        reason TEXT NOT NULL CHECK (reason IN ('permission', 'question', 'idle')),
        message TEXT,
        at INTEGER NOT NULL
    );",
    // 5 — Work Graph: typed links with confidence, source and validity in time. The
    // relations that existed as columns are carried over as observed links.
    "CREATE TABLE links (
        id INTEGER PRIMARY KEY,
        from_kind TEXT NOT NULL CHECK (from_kind IN ('task', 'session', 'commit', 'evidence', 'pull_request', 'note', 'branch')),
        from_id TEXT NOT NULL,
        relation TEXT NOT NULL CHECK (relation IN
            ('worked_on', 'implements', 'verifies', 'contains', 'decided_in', 'about', 'on_branch')),
        to_kind TEXT NOT NULL CHECK (to_kind IN ('task', 'session', 'commit', 'evidence', 'pull_request', 'note', 'branch')),
        to_id TEXT NOT NULL,
        confidence TEXT NOT NULL CHECK (confidence IN ('inferred', 'declared', 'observed', 'verified')),
        source TEXT NOT NULL,
        reason TEXT,
        valid_from INTEGER NOT NULL,
        replaced_at INTEGER
    );
    CREATE UNIQUE INDEX links_current ON links (from_kind, from_id, relation, to_kind, to_id)
        WHERE replaced_at IS NULL;
    CREATE INDEX links_to ON links (to_kind, to_id);
    INSERT INTO links (from_kind, from_id, relation, to_kind, to_id, confidence, source, reason, valid_from)
        SELECT 'session', id, 'worked_on', 'task', task_id, 'observed', 'migration', 'session on the task', created_at
        FROM sessions WHERE task_id IS NOT NULL;
    INSERT INTO links (from_kind, from_id, relation, to_kind, to_id, confidence, source, reason, valid_from)
        SELECT 'note', id, 'about', 'task', task_id, 'observed', 'migration', 'note on the task', at
        FROM notes WHERE task_id IS NOT NULL;
    INSERT INTO links (from_kind, from_id, relation, to_kind, to_id, confidence, source, reason, valid_from)
        SELECT 'note', id, 'decided_in', 'session', session_id, 'observed', 'migration', 'note taken in the session', at
        FROM notes WHERE session_id IS NOT NULL;
    INSERT INTO links (from_kind, from_id, relation, to_kind, to_id, confidence, source, reason, valid_from)
        SELECT 'evidence', id, 'about', 'task', task_id, 'observed', 'migration', 'evidence on the task', at
        FROM evidence WHERE task_id IS NOT NULL;
    INSERT INTO links (from_kind, from_id, relation, to_kind, to_id, confidence, source, reason, valid_from)
        SELECT 'evidence', id, 'verifies', 'commit', commit_sha, 'observed', 'migration', 'evidence recorded at the commit', at
        FROM evidence WHERE commit_sha IS NOT NULL;",
    // 6 — Verify Work: who stands behind a piece of evidence (koon ran it, a hook saw
    // it, someone said it), how long it took, its counts and the end of its output.
    "ALTER TABLE evidence ADD COLUMN source TEXT NOT NULL DEFAULT 'declared'
        CHECK (source IN ('observed', 'declared', 'verified'));
    ALTER TABLE evidence ADD COLUMN duration_ms INTEGER;
    ALTER TABLE evidence ADD COLUMN passed_count INTEGER;
    ALTER TABLE evidence ADD COLUMN total_count INTEGER;
    ALTER TABLE evidence ADD COLUMN output TEXT;",
    // 7 — Failure Handoff: the exit code of a failed check.
    "ALTER TABLE evidence ADD COLUMN exit_code INTEGER;",
    // 8 — Acceptance criteria: the check that proves one, or who verified it and when.
    "CREATE TABLE criterion_marks (
        task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
        text TEXT NOT NULL,
        check_name TEXT,
        verified_by TEXT,
        verified_at INTEGER,
        PRIMARY KEY (task_id, text)
    );",
    // 9 — Delivery: pull requests as last read from GitHub (a cache, read-only).
    "CREATE TABLE pull_requests (
        url TEXT PRIMARY KEY,
        number INTEGER NOT NULL,
        title TEXT NOT NULL,
        state TEXT NOT NULL CHECK (state IN ('open', 'draft', 'merged', 'closed')),
        head TEXT NOT NULL,
        review TEXT,
        merge_state TEXT,
        checks_passed INTEGER NOT NULL DEFAULT 0,
        checks_failed INTEGER NOT NULL DEFAULT 0,
        checks_pending INTEGER NOT NULL DEFAULT 0,
        failing TEXT NOT NULL DEFAULT '',
        fetched_at INTEGER NOT NULL
    );",
    // 10 — Failed CI to Agent: the commit CI ran on.
    "ALTER TABLE pull_requests ADD COLUMN head_sha TEXT;",
    // 11 — Review Inbox: unresolved review threads on the person's open pull requests.
    "CREATE TABLE review_threads (
        id INTEGER PRIMARY KEY,
        pr_url TEXT NOT NULL,
        path TEXT NOT NULL,
        line INTEGER,
        author TEXT NOT NULL,
        body TEXT NOT NULL,
        hunk TEXT NOT NULL,
        url TEXT NOT NULL
    );
    CREATE INDEX review_threads_pr ON review_threads (pr_url);",
    // 12 — Sync Preview: every remote write and what came of it.
    "CREATE TABLE remote_writes (
        id INTEGER PRIMARY KEY,
        at INTEGER NOT NULL,
        target TEXT NOT NULL,
        detail TEXT NOT NULL,
        outcome TEXT NOT NULL CHECK (outcome IN ('confirmed', 'failed', 'unknown')),
        message TEXT
    );",
    // 13 — Delivery Timeline: when a pull request opened and merged, and its merge commit.
    "ALTER TABLE pull_requests ADD COLUMN created_at INTEGER;
    ALTER TABLE pull_requests ADD COLUMN merged_at INTEGER;
    ALTER TABLE pull_requests ADD COLUMN merge_sha TEXT;",
    // 14 — Project Brain: a note's last recall (selective forgetting) and whether the
    // person chose it for the next agent's card.
    "ALTER TABLE notes ADD COLUMN recalled_at INTEGER;
    ALTER TABLE notes ADD COLUMN in_card INTEGER NOT NULL DEFAULT 0;",
    // 15 — Decision Capture: the message a note was captured from.
    "ALTER TABLE notes ADD COLUMN origin_session TEXT;
    ALTER TABLE notes ADD COLUMN origin_file TEXT;
    ALTER TABLE notes ADD COLUMN origin_excerpt TEXT;",
    // 16 — Loop Stats: when a task was marked done, kept by the database itself so every
    // path (screen, CLI, Backlog.md, trackers) records it; reopening clears it.
    "ALTER TABLE tasks ADD COLUMN done_at INTEGER;
    UPDATE tasks SET done_at = updated_at WHERE status = 'done';
    CREATE TRIGGER tasks_done AFTER UPDATE OF status ON tasks
        WHEN NEW.status = 'done' AND OLD.status != 'done'
        BEGIN UPDATE tasks SET done_at = CAST(strftime('%s', 'now') AS INTEGER) WHERE id = NEW.id; END;
    CREATE TRIGGER tasks_reopened AFTER UPDATE OF status ON tasks
        WHEN NEW.status != 'done'
        BEGIN UPDATE tasks SET done_at = NULL WHERE id = NEW.id; END;",
    // 17 — Automatic Checkpoints: what one finished agent turn left, from observed facts.
    "CREATE TABLE checkpoints (
        id INTEGER PRIMARY KEY,
        session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
        at INTEGER NOT NULL,
        head TEXT,
        changes TEXT,
        files TEXT NOT NULL DEFAULT '[]',
        commands INTEGER NOT NULL DEFAULT 0,
        errors INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX checkpoints_task ON checkpoints(task_id, at);",
    // 18 — Dependency Awareness and Work Graph suggestions: tracker issues and their
    // `blocks` links; suggestions the person rejected, kept so they never come back.
    "CREATE TABLE links_new (
        id INTEGER PRIMARY KEY,
        from_kind TEXT NOT NULL CHECK (from_kind IN ('task', 'session', 'commit', 'evidence', 'pull_request', 'note', 'branch', 'issue')),
        from_id TEXT NOT NULL,
        relation TEXT NOT NULL CHECK (relation IN
            ('worked_on', 'implements', 'verifies', 'contains', 'decided_in', 'about', 'on_branch', 'blocks')),
        to_kind TEXT NOT NULL CHECK (to_kind IN ('task', 'session', 'commit', 'evidence', 'pull_request', 'note', 'branch', 'issue')),
        to_id TEXT NOT NULL,
        confidence TEXT NOT NULL CHECK (confidence IN ('inferred', 'declared', 'observed', 'verified')),
        source TEXT NOT NULL,
        reason TEXT,
        valid_from INTEGER NOT NULL,
        replaced_at INTEGER
    );
    INSERT INTO links_new SELECT * FROM links;
    DROP TABLE links;
    ALTER TABLE links_new RENAME TO links;
    CREATE UNIQUE INDEX links_current ON links (from_kind, from_id, relation, to_kind, to_id)
        WHERE replaced_at IS NULL;
    CREATE INDEX links_to ON links (to_kind, to_id);
    CREATE TABLE rejected_links (
        from_kind TEXT NOT NULL,
        from_id TEXT NOT NULL,
        relation TEXT NOT NULL,
        to_kind TEXT NOT NULL,
        to_id TEXT NOT NULL,
        at INTEGER NOT NULL,
        PRIMARY KEY (from_kind, from_id, relation, to_kind, to_id)
    );",
];

/// Applies every migration newer than the database's `user_version`.
pub(super) fn migrate(conn: &Connection) -> Result<()> {
    migrate_to(conn, MIGRATIONS.len())
}

/// Applies the migrations newer than the database's `user_version`, up to `version`
/// (tests build an older store this way).
pub(super) fn migrate_to(conn: &Connection, version: usize) -> Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let current = usize::try_from(current).unwrap_or(0);
    for (index, sql) in MIGRATIONS.iter().enumerate().take(version).skip(current) {
        conn.execute_batch(&format!(
            "BEGIN; {sql} PRAGMA user_version = {}; COMMIT;",
            index + 1
        ))?;
    }
    Ok(())
}
