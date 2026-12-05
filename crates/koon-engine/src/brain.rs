//! The Project Brain: what the project knows beyond any task — decisions, dead ends and
//! discoveries — with where each came from and how much it can be trusted. Old
//! discoveries nobody recalls go dormant (out of cards, still searchable); nothing is
//! ever deleted without a person deciding it.

use crate::store::{Note, NoteKind, NoteSource};

/// A discovery neither written nor recalled for this long goes dormant (60 days).
pub const DORMANT_AFTER: i64 = 60 * 86_400;

/// How a note stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Said by the person, seen by koon, or backed by evidence.
    Confirmed,
    /// Proposed by an agent: worth reading, not yet confirmed.
    Proposed,
    /// An old discovery nobody recalled: out of cards, kept, searchable.
    Dormant,
    /// A newer note took its place.
    Replaced,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Proposed => "proposed",
            Self::Dormant => "dormant",
            Self::Replaced => "replaced",
        }
    }
}

/// Who says so when the person writes a note themself.
const PERSON: [&str; 2] = ["me", "person"];

/// Whether `note` is dormant at `now`: a discovery not written nor recalled for 60 days.
pub fn dormant(note: &Note, now: i64) -> bool {
    let last = note.recalled_at.unwrap_or(note.at).max(note.at);
    note.kind == NoteKind::Finding && now - last > DORMANT_AFTER
}

pub fn status(note: &Note, now: i64) -> Status {
    if note.superseded_at.is_some() {
        return Status::Replaced;
    }
    if dormant(note, now) {
        return Status::Dormant;
    }
    let by_person = note.actor.as_deref().is_none_or(|a| PERSON.contains(&a));
    match note.source {
        NoteSource::Verified | NoteSource::Observed => Status::Confirmed,
        NoteSource::Declared if by_person => Status::Confirmed,
        NoteSource::Declared => Status::Proposed,
    }
}

/// Where a note comes from, in words: `claude in S-6`, `you`, or `no source` when koon
/// cannot say.
pub fn source(note: &Note) -> String {
    let who = match note.actor.as_deref() {
        Some(a) if PERSON.contains(&a) => Some("you".to_string()),
        Some(a) => Some(a.to_string()),
        None => None,
    };
    match (who, note.session_id) {
        (Some(who), Some(s)) => format!("{who} in S-{s}"),
        (Some(who), None) => who,
        (None, Some(s)) => format!("S-{s}"),
        (None, None) => "no source".to_string(),
    }
}

/// The project notes in the order they are shown: decisions, dead ends,
/// discoveries, then the rest, newest first in each; replaced ones are history.
pub fn project_rows(notes: &[Note]) -> Vec<&Note> {
    let rank = |k: NoteKind| match k {
        NoteKind::Decision => 0,
        NoteKind::DeadEnd => 1,
        NoteKind::Finding => 2,
        NoteKind::Next => 3,
        NoteKind::Note => 4,
    };
    let mut rows: Vec<&Note> = notes.iter().filter(|n| n.superseded_at.is_none()).collect();
    rows.sort_by_key(|n| (rank(n.kind), std::cmp::Reverse(n.at)));
    rows
}

#[cfg(test)]
mod tests {
    use super::{DORMANT_AFTER, Status, source, status};
    use crate::store::{Note, NoteKind, NoteSource};

    fn note(kind: NoteKind, source: NoteSource, actor: Option<&str>, at: i64) -> Note {
        Note {
            id: 1,
            task_id: None,
            branch: None,
            session_id: None,
            kind,
            source,
            text: "x".into(),
            actor: actor.map(Into::into),
            at,
            supersedes: None,
            superseded_at: None,
            recalled_at: None,
            in_card: false,
            origin: None,
        }
    }

    #[test]
    fn the_person_confirms_an_agent_proposes() {
        let now = 1_000;
        assert_eq!(
            status(
                &note(NoteKind::Decision, NoteSource::Declared, Some("me"), 900),
                now
            ),
            Status::Confirmed
        );
        assert_eq!(
            status(
                &note(
                    NoteKind::Decision,
                    NoteSource::Declared,
                    Some("claude"),
                    900
                ),
                now
            ),
            Status::Proposed
        );
        assert_eq!(
            status(
                &note(NoteKind::Finding, NoteSource::Verified, Some("claude"), 900),
                now
            ),
            Status::Confirmed
        );
    }

    #[test]
    fn an_old_discovery_nobody_recalls_goes_dormant_and_a_recall_wakes_it() {
        let now = 10 * DORMANT_AFTER;
        let mut old = note(NoteKind::Finding, NoteSource::Declared, Some("me"), 0);
        assert_eq!(status(&old, now), Status::Dormant);
        old.recalled_at = Some(now - 10);
        assert_eq!(status(&old, now), Status::Confirmed, "recalled: reinforced");
        let decision = note(NoteKind::Decision, NoteSource::Declared, Some("me"), 0);
        assert_eq!(
            status(&decision, now),
            Status::Confirmed,
            "decisions do not fade"
        );
    }

    #[test]
    fn a_note_says_where_it_came_from() {
        let mut n = note(NoteKind::Decision, NoteSource::Declared, Some("claude"), 0);
        n.session_id = Some(6);
        assert_eq!(source(&n), "claude in S-6");
        assert_eq!(
            source(&note(
                NoteKind::Decision,
                NoteSource::Declared,
                Some("me"),
                0
            )),
            "you"
        );
        assert_eq!(
            source(&note(NoteKind::Decision, NoteSource::Declared, None, 0)),
            "no source"
        );
    }
}
