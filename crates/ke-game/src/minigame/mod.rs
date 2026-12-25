//! The games inside the games.

pub mod pazaak;
pub mod ride;

use ke_frame::{ObjectId, Snapshot, StepInput};
use ke_reflect::Reflect;

use self::pazaak::Pazaak;
use self::ride::Ride;
use crate::content::Content;
use crate::script::{Ctx, Table};
use crate::world::World;

/// What the minigames keep.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "Minigames")]
pub struct State {
    /// The card game.
    pub pazaak: Pazaak,
    /// The race or the turret of the area.
    pub ride: Option<Box<Ride>>,
    /// K2: the parts of the party's swoop: its engine, its accelerator and its frame. Each is a row of `swoopupgrade.2da`,
    /// and 0 is none.
    pub swoop: [i32; 3],
}

impl State {
    /// Whether a number belongs to somebody or something in the race or at the turret. That isn't an object of the area, but
    /// its scripts can put off a part of what they do.
    pub(crate) fn has_number(&self, id: ObjectId) -> bool {
        self.ride.as_ref().is_some_and(|ride| ride.has_number(id))
    }
}

pub(crate) fn register(table: &mut Table) {
    pazaak::register(table);
    ride::register(table);
}

/// Lets a step go by in the game that goes on.
pub(crate) fn step(ctx: &mut Ctx<'_>, input: &StepInput) {
    pazaak::step(ctx);
    ride::step(ctx, input);
}

/// Puts the race or the turret into the picture of the world. The party isn't seen then (K1 0x0060fb40).
pub(crate) fn show(world: &World, content: &Content, picture: &mut Snapshot) {
    if let Some(ride) = &world.minigame.ride {
        picture.instances.retain(|instance| !world.party.contains(instance.object));
        ride.show(content, picture);
    }
}
