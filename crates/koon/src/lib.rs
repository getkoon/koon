//! koon: the open-source memory and continuity layer for agentic development.
//!
//! The Rust SDK. `Context` opens a workspace; `app` loads what koon knows and launches
//! agents; `claude` is the Claude Code integration (hooks, MCP server, status line).
//! The engine and the adapters are re-exported, so `koon::store` and `koon::history`
//! work as they are.

pub mod adr_plan;
pub mod app;
pub mod brief;
pub mod claude;
pub mod connect;
pub mod context;

pub use koon_adapters::*;
pub use koon_engine::*;
