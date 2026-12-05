//! The local record of every remote write and what came of it.

use anyhow::Result;

use super::{Change, Outcome};
use koon_engine::store::Store;

pub use koon_engine::store::Written;

/// Records a remote write and its outcome in the store.
pub fn record(store: &Store, change: &Change, outcome: &Outcome, at: i64) -> Result<()> {
    let detail = match change {
        Change::Status { before, after, .. } => format!("{before} → {after}"),
        Change::Comment { text, .. } => text.clone(),
        Change::PullRequest { title, .. } => title.clone(),
        Change::File { path, .. } | Change::Link { path, .. } => path.clone(),
        Change::BacklogDecision { title, .. } => title.clone(),
    };
    let message = match outcome {
        Outcome::Confirmed => None,
        Outcome::Failed(m) | Outcome::Unknown(m) => Some(m.as_str()),
    };
    store.record_write(&change.target(), &detail, outcome.word(), message, at)
}
