use ke_formats::ResRef;
use ke_reflect::Reflect;

use crate::{ObjectId, PartyCommand};

/// Something a screen, the console, a tool or a test route wants the game to do.
///
/// Only the game decides whether it is allowed. It runs with the next step and is part of a recording.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub enum Command {
    /// Give a global number a value.
    SetGlobalNumber {
        /// The name in `globalcat.2da`.
        name: String,
        /// The new value.
        value: i32,
    },
    /// Give a global switch a value.
    SetGlobalBoolean {
        /// The name in `globalcat.2da`.
        name: String,
        /// The new value.
        value: bool,
    },
    /// Leave this module for another.
    GoToModule {
        /// The module.
        module: ResRef,
        /// The tag of the waypoint to arrive at. Without one it is the entry of the module.
        waypoint: String,
    },
    /// Run a script as if `object` had called it.
    RunScript {
        /// The script.
        script: ResRef,
        /// The object it runs on.
        object: ObjectId,
    },
    /// Make fights easier or harder: the row in `difficultyopt.2da`, which the player sets in the options.
    SetDifficulty(u8),
    /// Do something with the party.
    Party(PartyCommand),
}
