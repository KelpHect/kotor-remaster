//! What a place is like: its music and sounds, the time of day in it, its fog and what falls from its sky.

mod sky;
mod sound;

use ke_formats::area::{Are, AreaRoom};
use ke_formats::{Lyt, ResId, ResType};
use ke_frame::SoundEvent;
use ke_math::Vec3;

pub use sky::{Daytime, Phase, Sky};
pub(crate) use sky::{fall, pass_time, settings, thunder};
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
pub(crate) fn begin(world: &mut World, output: &mut Output) {
    world.flights.clear();
    world.effects.forget_sounds();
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

/// K2: how strong the Force is in the room at a place (K2 0x0054b4f0).
pub(crate) fn force_at(world: &World, content: &Content, place: Vec3) -> i32 {
    let Some(rooms) = header(world, content).map(|area| &area.rooms) else { return 0 };
    if rooms.iter().all(|room| room.force_rating == 0) {
        return 0;
    }
    let layout = content.get::<Lyt>(ResId::new(world.area.name, ResType::LYT));
    let floor = content.ground().and_then(|ground| ground.floor(place.truncate()));
    let model = layout.zip(floor).and_then(|(layout, floor)| layout.rooms.get(floor.room)).map(|room| room.model);
    let is_it = |room: &&AreaRoom| model.is_some_and(|model| model.as_str().eq_ignore_ascii_case(&room.name));
    rooms.iter().find(is_it).map_or(0, |room| room.force_rating)
}

/// What the area says about the room that the leader is in.
fn room<'a>(world: &World, content: &'a Content) -> Option<&'a AreaRoom> {
    let name = world.area.scenery.seen_from();
    header(world, content)?.rooms.iter().find(|room| name.as_str().eq_ignore_ascii_case(&room.name))
}
