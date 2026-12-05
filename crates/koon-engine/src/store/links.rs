//! The Work Graph's links: what relates two things of the work (a session worked on a
//! task, evidence verifies a commit), with how sure koon is, what said so, and since
//! when. koon does not own the things; it owns the relations between them. A replaced
//! link is dated, never deleted.

use anyhow::{Result, bail};
use rusqlite::{OptionalExtension, params};

use super::Store;

/// Something of the work a link can point at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntityKind {
    Task,
    Session,
    Commit,
    Evidence,
    PullRequest,
    Note,
    Branch,
    /// A tracker issue, as `provider:key`.
    Issue,
}

/// How two things relate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Relation {
    /// A session worked on a task.
    WorkedOn,
    /// A commit or a branch implements a task.
    Implements,
    /// Evidence verifies a commit.
    Verifies,
    /// A pull request contains a commit.
    Contains,
    /// A note was decided in a session.
    DecidedIn,
    /// A note or evidence is about a task.
    About,
    /// A session or evidence happened on a branch.
    OnBranch,
    /// An issue blocks another (the tracker's own link).
    Blocks,
}

/// How sure koon is of a link. Only observed and verified links are facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Confidence {
    /// Guessed (a score, similar words): a suggestion until someone accepts it.
    Inferred,
    /// Said by a person or an agent.
    Declared,
    /// Seen directly by koon (a hook, a branch name, gh).
    Observed,
    /// Checked by koon against the thing itself (tests ran on that commit).
    Verified,
}

macro_rules! names {
    ($type:ty { $($variant:ident = $name:literal),* $(,)? }) => {
        impl $type {
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $name),* }
            }

            pub fn parse(text: &str) -> Option<Self> {
                match text { $($name => Some(Self::$variant),)* _ => None }
            }
        }
    };
}

names!(EntityKind {
    Task = "task",
    Session = "session",
    Commit = "commit",
    Evidence = "evidence",
    PullRequest = "pull_request",
    Note = "note",
    Branch = "branch",
    Issue = "issue",
});

names!(Relation {
    WorkedOn = "worked_on",
    Implements = "implements",
    Verifies = "verifies",
    Contains = "contains",
    DecidedIn = "decided_in",
    About = "about",
    OnBranch = "on_branch",
    Blocks = "blocks",
});

names!(Confidence {
    Inferred = "inferred",
    Declared = "declared",
    Observed = "observed",
    Verified = "verified",
});

impl Confidence {
    /// An inferred link is a suggestion: never shown or used as a fact until accepted.
    pub fn is_suggestion(self) -> bool {
        self == Self::Inferred
    }
}

/// One thing of the work: its kind and its id in its own source (a task id, a commit
/// sha, `owner/repo#248`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Entity {
    pub kind: EntityKind,
    pub id: String,
}

impl Entity {
    pub fn new(kind: EntityKind, id: impl ToString) -> Self {
        Self {
            kind,
            id: id.to_string(),
        }
    }
}

/// A link to record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewLink {
    pub from: Entity,
    pub relation: Relation,
    pub to: Entity,
    pub confidence: Confidence,
    /// What produced it: `hook`, `branch name`, `gh`, `person`, `agent:claude`…
    pub source: String,
    /// Why, in words (`branch feat/ABC-142 names ABC-142`).
    pub reason: Option<String>,
    pub at: i64,
}

/// A recorded link; `replaced_at` is set once something newer took its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub id: i64,
    pub from: Entity,
    pub relation: Relation,
    pub to: Entity,
    pub confidence: Confidence,
    pub source: String,
    pub reason: Option<String>,
    pub valid_from: i64,
    pub replaced_at: Option<i64>,
}

const COLUMNS: &str = "id, from_kind, from_id, relation, to_kind, to_id, confidence, source, \
     reason, valid_from, replaced_at";

impl Store {
    /// Records a link. The same link already current is kept as it is; the same link
    /// with another confidence takes its place (the old one is dated, not deleted).
    pub fn link(&self, new: &NewLink) -> Result<Link> {
        if let Some(current) = self.current_link(&new.from, new.relation, &new.to)? {
            if current.confidence == new.confidence {
                return Ok(current);
            }
            self.replace_link(current.id, new.at)?;
        }
        self.conn.execute(
            "INSERT INTO links (from_kind, from_id, relation, to_kind, to_id, confidence, source,
                reason, valid_from) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                new.from.kind.as_str(),
                new.from.id,
                new.relation.as_str(),
                new.to.kind.as_str(),
                new.to.id,
                new.confidence.as_str(),
                new.source,
                new.reason,
                new.at
            ],
        )?;
        self.link_by_id(self.conn.last_insert_rowid())
    }

    /// Dates a link out: it stays in history, no longer current.
    pub fn replace_link(&self, id: i64, at: i64) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE links SET replaced_at = ?2 WHERE id = ?1 AND replaced_at IS NULL",
            params![id, at],
        )?;
        if changed == 0 {
            bail!("link {id} does not exist or was already replaced");
        }
        Ok(())
    }

    /// Current links from or to `entity`, oldest first.
    pub fn links_of(&self, entity: &Entity) -> Result<Vec<Link>> {
        self.query_links(entity, "AND replaced_at IS NULL")
    }

    /// Every current link of the store (the graph the screens query).
    pub fn current_links(&self) -> Result<Vec<Link>> {
        let sql = format!("SELECT {COLUMNS} FROM links WHERE replaced_at IS NULL ORDER BY id");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], row_to_link)?;
        rows.map(|r| r.map_err(Into::into).and_then(|l| l))
            .collect()
    }

    /// A person accepts a suggestion: the same link, declared by them; the guess is dated.
    pub fn accept_link(&self, id: i64, at: i64) -> Result<Link> {
        let guess = self.link_by_id(id)?;
        self.link(&NewLink {
            from: guess.from,
            relation: guess.relation,
            to: guess.to,
            confidence: Confidence::Declared,
            source: "person".to_string(),
            reason: guess.reason.map(|r| format!("accepted: {r}")),
            at,
        })
    }

    /// Rejects a suggestion: dated out, and remembered so it is never suggested again.
    pub fn reject_link(&self, id: i64, at: i64) -> Result<()> {
        let guess = self.link_by_id(id)?;
        anyhow::ensure!(
            guess.confidence.is_suggestion(),
            "link {id} is not a suggestion"
        );
        self.conn.execute(
            "INSERT OR IGNORE INTO rejected_links (from_kind, from_id, relation, to_kind, to_id, at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                guess.from.kind.as_str(),
                guess.from.id,
                guess.relation.as_str(),
                guess.to.kind.as_str(),
                guess.to.id,
                at
            ],
        )?;
        self.replace_link(id, at)
    }

    /// Records a suggestion unless the person rejected it before or a link already holds.
    pub fn suggest_link(&self, new: &NewLink) -> Result<Option<Link>> {
        let rejected: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM rejected_links WHERE from_kind = ?1 AND from_id = ?2
               AND relation = ?3 AND to_kind = ?4 AND to_id = ?5)",
            params![
                new.from.kind.as_str(),
                new.from.id,
                new.relation.as_str(),
                new.to.kind.as_str(),
                new.to.id
            ],
            |r| r.get(0),
        )?;
        if rejected
            || self
                .current_link(&new.from, new.relation, &new.to)?
                .is_some()
        {
            return Ok(None);
        }
        self.link(new).map(Some)
    }

    /// Every link from or to `entity`, replaced ones included, oldest first.
    pub fn link_history(&self, entity: &Entity) -> Result<Vec<Link>> {
        self.query_links(entity, "")
    }

    fn query_links(&self, entity: &Entity, filter: &str) -> Result<Vec<Link>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM links
             WHERE ((from_kind = ?1 AND from_id = ?2) OR (to_kind = ?1 AND to_id = ?2)) {filter}
             ORDER BY valid_from, id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![entity.kind.as_str(), entity.id], row_to_link)?;
        rows.map(|r| r.map_err(Into::into).and_then(|l| l))
            .collect()
    }

    fn current_link(&self, from: &Entity, relation: Relation, to: &Entity) -> Result<Option<Link>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM links WHERE from_kind = ?1 AND from_id = ?2 AND relation = ?3
             AND to_kind = ?4 AND to_id = ?5 AND replaced_at IS NULL"
        );
        let found = self
            .conn
            .query_row(
                &sql,
                params![
                    from.kind.as_str(),
                    from.id,
                    relation.as_str(),
                    to.kind.as_str(),
                    to.id
                ],
                row_to_link,
            )
            .optional()?;
        found.transpose()
    }

    fn link_by_id(&self, id: i64) -> Result<Link> {
        let sql = format!("SELECT {COLUMNS} FROM links WHERE id = ?1");
        self.conn.query_row(&sql, params![id], row_to_link)?
    }

    /// Current `relation` links from `from` to any entity of `kind`: replaced when the
    /// relation now points elsewhere (a session attached to another task).
    pub fn relink(&self, new: &NewLink) -> Result<Link> {
        for old in self.links_of(&new.from)? {
            let same_relation = old.from == new.from && old.relation == new.relation;
            if same_relation && old.to.kind == new.to.kind && old.to != new.to {
                self.replace_link(old.id, new.at)?;
            }
        }
        self.link(new)
    }

    /// Dates out every current `relation` link from `from` (a session detached).
    pub fn unlink(&self, from: &Entity, relation: Relation, at: i64) -> Result<()> {
        for old in self.links_of(from)? {
            if old.from == *from && old.relation == relation {
                self.replace_link(old.id, at)?;
            }
        }
        Ok(())
    }
}

impl NewLink {
    /// A link koon saw itself (it recorded both ends).
    pub fn observed(from: Entity, relation: Relation, to: Entity, reason: &str, at: i64) -> Self {
        Self {
            from,
            relation,
            to,
            confidence: Confidence::Observed,
            source: "koon".to_string(),
            reason: Some(reason.to_string()),
            at,
        }
    }
}

impl Store {
    /// Erases every link of `entity` for good (forgetting must leave no trace).
    pub(super) fn erase_links(&self, entity: &Entity) -> Result<()> {
        self.conn.execute(
            "DELETE FROM links WHERE (from_kind = ?1 AND from_id = ?2) OR (to_kind = ?1 AND to_id = ?2)",
            params![entity.kind.as_str(), entity.id],
        )?;
        Ok(())
    }
}

type Row<'a> = rusqlite::Row<'a>;

/// A row as a link; an unknown name in the database is an error, not a guess.
fn row_to_link(row: &Row<'_>) -> rusqlite::Result<Result<Link>> {
    let text = |i: usize| row.get::<_, String>(i);
    let (from_kind, relation, to_kind, confidence) = (text(1)?, text(3)?, text(4)?, text(6)?);
    let entity = |kind: &str, id: String| {
        EntityKind::parse(kind)
            .map(|kind| Entity { kind, id })
            .ok_or_else(|| anyhow::anyhow!("unknown entity kind '{kind}' in links"))
    };
    let build = || -> Result<Link> {
        Ok(Link {
            id: row.get(0)?,
            from: entity(&from_kind, row.get(2)?)?,
            relation: Relation::parse(&relation)
                .ok_or_else(|| anyhow::anyhow!("unknown relation '{relation}' in links"))?,
            to: entity(&to_kind, row.get(5)?)?,
            confidence: Confidence::parse(&confidence)
                .ok_or_else(|| anyhow::anyhow!("unknown confidence '{confidence}' in links"))?,
            source: row.get(7)?,
            reason: row.get(8)?,
            valid_from: row.get(9)?,
            replaced_at: row.get(10)?,
        })
    };
    Ok(build())
}

#[cfg(test)]
mod tests {
    use super::{Confidence, Entity, EntityKind, NewLink, Relation};
    use crate::store::Store;

    fn worked_on(task: i64, confidence: Confidence, at: i64) -> NewLink {
        NewLink {
            from: Entity::new(EntityKind::Session, 7),
            relation: Relation::WorkedOn,
            to: Entity::new(EntityKind::Task, task),
            confidence,
            source: "test".into(),
            reason: Some("started on the task".into()),
            at,
        }
    }

    #[test]
    fn a_link_keeps_its_kind_confidence_source_reason_and_time() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let link = store.link(&worked_on(3, Confidence::Observed, 100))?;
        assert_eq!(link.relation, Relation::WorkedOn);
        assert_eq!(link.to, Entity::new(EntityKind::Task, 3));
        assert_eq!(
            (link.confidence, link.source.as_str()),
            (Confidence::Observed, "test")
        );
        assert_eq!((link.valid_from, link.replaced_at), (100, None));
        assert_eq!(link.reason.as_deref(), Some("started on the task"));
        Ok(())
    }

    #[test]
    fn recording_the_same_link_twice_keeps_one() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let first = store.link(&worked_on(3, Confidence::Observed, 100))?;
        let again = store.link(&worked_on(3, Confidence::Observed, 200))?;
        assert_eq!(first, again);
        let task = Entity::new(EntityKind::Task, 3);
        assert_eq!(store.link_history(&task)?.len(), 1);
        Ok(())
    }

    #[test]
    fn a_link_that_changes_is_dated_and_kept_in_history() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        store.link(&worked_on(3, Confidence::Inferred, 100))?;
        // Seen for real later: the guess is replaced, not erased.
        store.link(&worked_on(3, Confidence::Observed, 200))?;
        let task = Entity::new(EntityKind::Task, 3);
        let current = store.links_of(&task)?;
        assert_eq!(current.len(), 1);
        assert_eq!(current[0].confidence, Confidence::Observed);
        let history = store.link_history(&task)?;
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].replaced_at, Some(200));
        Ok(())
    }

    #[test]
    fn relinking_moves_a_relation_and_keeps_where_it_was() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        store.relink(&worked_on(3, Confidence::Declared, 100))?;
        store.relink(&worked_on(4, Confidence::Declared, 200))?;
        assert!(
            store
                .links_of(&Entity::new(EntityKind::Task, 3))?
                .is_empty()
        );
        assert_eq!(store.links_of(&Entity::new(EntityKind::Task, 4))?.len(), 1);
        assert_eq!(
            store.link_history(&Entity::new(EntityKind::Task, 3))?.len(),
            1
        );
        Ok(())
    }

    #[test]
    fn only_inferred_links_are_suggestions() {
        assert!(Confidence::Inferred.is_suggestion());
        assert!(!Confidence::Declared.is_suggestion());
        assert!(!Confidence::Observed.is_suggestion() && !Confidence::Verified.is_suggestion());
    }
}
