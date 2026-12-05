//! What koon knows and does, without any screen: the workspace data, launching agents,
//! continuity between them. A command line, an interface or another crate builds on it.

mod banner;
pub mod continuity;
mod data;
mod launch;
mod load;
mod request;

pub use banner::banner_lines;
pub use data::Data;
pub use launch::{Outcome, Prepared, prepare, run_agent};
pub use load::load;
pub use request::LaunchRequest;
