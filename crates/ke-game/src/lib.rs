//! The simulation of both games, in fixed steps of 1/60 s.
//!
//! Its state lives in one [`World`] and in nothing else. The same start, inputs and random seeds give the same state at
//! every step. The README of this crate says how the parts fit together and where a new one goes.

#![forbid(unsafe_code)]

pub mod ai;
pub mod ambience;
pub mod animation;
pub mod appearance;
pub mod area;
mod campaign;
pub mod cinema;
mod clock;
pub mod combat;
mod content;
mod creation;
pub mod dialogue;
pub mod door;
pub mod effect;
pub mod encounter;
pub mod event;
pub mod faction;
pub mod flight;
mod frame;
mod globals;
pub mod growth;
pub mod item;
pub mod journal;
mod lengths;
pub mod map;
pub mod messages;
mod midway;
pub mod minigame;
pub mod module;
pub mod movement;
pub mod object;
mod output;
pub mod party;
pub mod placeable;
mod portrait;
pub mod power;
mod random;
pub mod save;
pub mod script;
mod step;
pub mod target;
pub mod task;
mod trace;
pub mod trap;
pub mod trigger;
mod turn;
mod world;

pub use campaign::{Campaign, saves_itself};
pub use clock::{Clock, Time, TimeOfDay};
pub use content::{Content, Resource};
pub use creation::{NewCharacter, first_module};
pub use frame::{snapshot, view};
pub use globals::{Global, Globals};
pub use lengths::Lengths;
pub use midway::{Attached, Begun, Met, Midway, Noted, Owned};
pub use output::{Happening, Output};
pub use party::Party;
pub use random::Streams;
pub use step::step;
pub use trace::Trace;
pub use turn::{Level, Turns};
pub use world::World;

/// Fills the table of script actions. Each family has one line here.
fn register(table: &mut script::Table) {
    script::basic::register(table);
    clock::register(table);
    cinema::register(table);
    object::handlers::register(table);
    object::creation::register(table);
    object::creature::register(table);
    object::handling::register(table);
    object::lock::register(table);
    object::look::register(table);
    object::touch::register(table);
    door::register(table);
    placeable::register(table);
    faction::register(table);
    ai::handlers::register(table);
    event::register(table);
    effect::register(table);
    power::register(table);
    globals::register(table);
    minigame::register(table);
    item::register(table);
    campaign::register(table);
    area::register(table);
    animation::handlers::register(table);
    encounter::register(table);
    ambience::register(table);
    map::register(table);
    trap::register(table);
    trigger::register(table);
    party::register(table);
    dialogue::register(table);
    journal::register(table);
    growth::register(table);
    creation::register(table);
    task::register(table);
    movement::register(table);
    combat::handlers::register(table);
}
