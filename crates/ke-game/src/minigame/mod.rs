//! The games inside the games.

pub mod pazaak;

use ke_reflect::Reflect;

use crate::script::Table;
use pazaak::Pazaak;

/// What the minigames keep.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "Minigames")]
pub struct State {
    /// The card game.
    pub pazaak: Pazaak,
}

pub(crate) fn register(table: &mut Table) {
    pazaak::register(table);
}
