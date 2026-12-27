//! Worker threads for the work of a frame and for loading in the background.
//!
//! [`Workers`] share the work of a frame: whoever hands it out takes part in it and goes on when all of it is done.
//! [`Background`] threads load files while the game runs. Their priority is lower, so the frame goes first.
//!
//! Workers never decide an order: results are joined in the order they were asked for.

mod background;
mod team;
mod workers;

pub use background::{Background, Requests, promptly, quietly};
pub use workers::{Scope, Workers};

/// How many threads the machine runs at once.
fn hardware_threads() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}
