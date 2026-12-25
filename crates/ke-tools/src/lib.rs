//! Everything the engine can do as a command and everything it knows as a query, for people and for agents.
//!
//! **The engine's side.** The parts of the engine name their commands with [`ke_reflect::commands`]. [`Tools`] joins them to
//! one list and adds what works for every part: `describe`, `read`, `change`, `undo` and others. The [`Server`] takes calls
//! from outside, and the engine answers them between two steps.
//!
//! **The other side.** The program `ke` starts an engine without a window or finds a running one, and passes on commands
//! from the command line or, as an MCP server, from an agent. [`Engine`] is its connection.
//!
//! Every call has a time limit and gets an answer, also when the engine hangs or crashes.

#![forbid(unsafe_code)]

mod desk;
mod engine;
mod history;
mod server;
mod tools;
mod wire;

pub use engine::Engine;
pub use server::Server;
pub use tools::Tools;
pub use wire::{Failure, FailureKind, Request, Response};
