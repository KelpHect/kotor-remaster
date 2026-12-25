//! The plain data that the threads of the engine exchange.
//!
//! Input and commands go to the game; snapshots, interface views and sound events come out. No logic lives here, so
//! that the game, the renderer, the interface and the audio don't depend on each other.

mod object;

pub use object::ObjectId;
