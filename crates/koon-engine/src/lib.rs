//! koon's engine: the model of the work and its memory — tasks, sessions, notes,
//! evidence, checkpoints and the Work Graph, stored in SQLite. No network, no agent.

pub mod acceptance;
pub mod adr;
pub mod badge;
pub mod brain;
pub mod checks;
pub mod errlog;
pub mod finding;
pub mod fit;
pub mod freshness;
pub mod git;
pub mod graph;
pub mod identity;
pub mod memory;
pub mod passport;
pub mod paths;
pub mod places;
pub mod pulls;
pub mod quote;
pub mod replay;
pub mod store;
pub mod suggest;
pub mod targets;
pub mod time;
pub mod timings;
pub mod verify;
pub mod workflow;
pub mod workspace;
pub mod worktree;
