//! What a place is like: its music and sounds, the time of day in it, its fog and what falls from its sky.

mod sky;
mod sound;

use ke_formats::area::{Are, AreaRoom};
use ke_formats::{ResId, ResType};
use ke_frame::SoundEvent;

pub use sky::{Daytime, Phase, Sky};
pub(crate) use sky::{fall, pass_time, settings};
pub use sound::{Emitter, Score, fight, heard};
pub(crate) use sound::{forget_plays, room_sound, tracks};

use crate::content::Content;
use crate::module::Stage;
use crate::output::Output;
use crate::script::{Ctx, Table};
use crate::world::World;

pub(crate) fn register(table: &mut Table) {
    sound::register(table);
    sky::register(table);
}

/// What the area says about itself, without the objects in it.
pub(crate) fn header<'a>(world: &World, content: &'a Content) -> Option<&'a Are> {
    content.get(ResId::new(world.area.name, ResType::ARE))
}

/// The party has arrived: everything in the area can be heard from now on.
pub(crate) fn begin(world: &World, output: &mut Output) {
    output.sounds.push(SoundEvent::EnterArea(Box::new(heard(world))));
}

/// The leader has come to another room, and it echoes differently there.
pub(crate) fn enter_room(ctx: &mut Ctx<'_>) {
    if ctx.world.module.stage == Stage::Open
        && let Some(sound) = room_sound(ctx.world, ctx.content)
    {
        ctx.output.sounds.push(SoundEvent::Room(sound));
    }
}

/// What the area says about the room that the leader is in.
fn room<'a>(world: &World, content: &'a Content) -> Option<&'a AreaRoom> {
    let name = world.area.scenery.seen_from();
    header(world, content)?.rooms.iter().find(|room| name.as_str().eq_ignore_ascii_case(&room.name))
}
